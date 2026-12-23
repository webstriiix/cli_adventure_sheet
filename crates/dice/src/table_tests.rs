use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::Rolled;

/// A window of 160 by 45 cells with the result in its corner.
fn surface() -> Surface {
    Surface {
        size: Vec2::new(1600.0, 900.0),
        panel: (Vec2::new(960.0, 760.0), Vec2::new(640.0, 140.0)),
        largest: 1.0,
    }
}

fn throw(expr: &str, surface: Surface) -> (Rolled, Throw) {
    static SEED: AtomicU64 = AtomicU64::new(1);
    let seed = SEED.fetch_add(1, Ordering::Relaxed);
    let rolled = Rolled::new(expr.into(), seed);
    let throw = Throw::new(&rolled.tray.dice, rolled.thrown, surface, seed);
    (rolled, throw)
}

fn walk(expr: &str, mut check: impl FnMut(&[Spot], bool)) -> f32 {
    let (rolled, mut throw) = throw(expr, surface());
    let mut time = 0.0;
    while !throw.finished() {
        check(&throw.spots(surface().size), false);
        throw.advance(STEP);
        time += STEP;
    }
    let spots = throw.spots(surface().size);
    check(&spots, true);
    assert_eq!(spots.len(), rolled.tray.dice.len());
    for (spot, die) in spots.iter().zip(&rolled.tray.dice) {
        let shape = Shape::get(Kind::new(die.sides, die.final_value));
        assert_eq!(shape.on_top(spot.rotation).0, die.final_value, "{expr}");
    }
    time
}

#[test]
fn every_die_ends_with_its_value_on_top() {
    for expr in [
        "d4", "d6", "d8", "d10", "d12", "d20", "d100", "2d20kh1", "3d6!",
    ] {
        for _ in 0..3 {
            walk(expr, |_, _| {});
        }
    }
}

#[test]
fn dice_stay_on_the_screen_and_off_the_result() {
    for (expr, times) in [("d20", 10), ("d4+d6+d8+d10+d12+d20", 3), ("20d6", 1)] {
        let mut touched = 0;
        for _ in 0..times {
            walk(expr, |spots, at_rest| {
                for spot in spots {
                    let edge = spot.center.min(surface().size - spot.center).min_element();
                    // A corner of a die can dip into a wall for a moment.
                    assert!(edge > spot.radius * 0.2, "{expr}: {spot:?}");
                    touched += usize::from(edge < spot.radius * 1.05);
                    let corner = surface().panel.0;
                    let covers = (spot.center + spot.radius * 0.4).cmpgt(corner).all();
                    assert!(!(at_rest && covers), "{expr} covers the result: {spot:?}");
                }
            });
        }
        assert!(touched > 0, "{expr} never reached an edge");
    }
}

#[test]
fn a_throw_does_not_take_long() {
    let times: Vec<f32> = (0..10).map(|_| walk("d20", |_, _| {})).collect();
    let mean = times.iter().sum::<f32>() / 10.0;
    assert!((1.0..4.5).contains(&mean), "{mean} s");
}

#[test]
fn dice_roll_on_a_phone_too() {
    for (expr, times, largest) in [
        ("d20", 10, 1.0),
        ("d20", 10, 2.0),
        ("2d20kh1", 5, 2.0),
        ("d4+d6+d8+d10+d12+d20", 3, 2.0),
        ("20d6", 1, 2.0),
    ] {
        let phone = Surface {
            size: Vec2::new(412.0, 660.0),
            panel: (Vec2::ZERO, Vec2::ZERO),
            largest,
        };
        for _ in 0..times {
            let (rolled, throw) = throw(expr, phone);
            let frames: Vec<_> = throw.frames().collect();
            for spot in frames.iter().flatten() {
                let edge = spot.center.min(phone.size - spot.center).min_element();
                assert!(edge > spot.radius * 0.2, "{expr}: {spot:?}");
            }
            let rest = frames.last().unwrap();
            assert_eq!(rest.len(), rolled.tray.dice.len());
            for (spot, die) in rest.iter().zip(&rolled.tray.dice) {
                let shape = Shape::get(Kind::new(die.sides, die.final_value));
                assert_eq!(shape.on_top(spot.rotation).0, die.final_value, "{expr}");
            }
            let seconds = frames.len() as f32 * STEP;
            assert!((0.7..6.5).contains(&seconds), "{expr}: {seconds} s");
        }
    }
}
