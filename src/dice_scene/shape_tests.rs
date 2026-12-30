use tinhorn_core::app::App as Tray;

use super::*;
use crate::app::dice::{D20Mode, DiceTray, RollKind, RollRequest};

fn roll(expr: &str) -> DiceTray {
    DiceTray::new(RollRequest {
        title: String::new(),
        kind: RollKind::Custom(expr.into()),
        mode: D20Mode::Normal,
        note: String::new(),
        mode_note: String::new(),
        damage: None,
    })
}

/// Moves on by uneven frames, as on a real screen.
fn settle(tray: &mut Tray) {
    let frames = [0.033, 0.034, 0.051, 0.016, 0.2, 0.007];
    for dt in frames.iter().cycle().take(20_000) {
        if tray.all_settled() {
            return;
        }
        tray.update(*dt);
    }
    panic!("still rolling");
}

#[test]
fn the_rolled_value_ends_up_on_top() {
    // An exploding die adds dice while others roll.
    for expr in [
        "d4", "d6", "d8", "d10", "d12", "d20", "d100", "d3", "2d20kl1", "6d6!", "8d8+4d10",
    ] {
        for _ in 0..25 {
            let mut dice = roll(expr);
            settle(&mut dice.tray);
            assert_eq!(dice.turns.len(), pieces(&dice.tray.dice).count());
            for (piece, turn) in pieces(&dice.tray.dice).zip(&dice.turns) {
                let shape = Shape::get(piece.kind);
                let rest = dice.tray.dice[piece.die].rot;
                let (top, height) = shape.on_top(rest * *turn);
                assert_eq!(top, piece.value, "{piece:?} at height {height}");
            }
        }
    }
}

#[test]
fn every_value_can_be_turned_up() {
    for sides in [4, 6, 8, 10, 12, 20] {
        let shape = Shape::get(Kind::new(sides, 1));
        for value in 1..=sides {
            // Not 0, where a d4 has two corners on top.
            for i in 1..20 {
                let axis = Vec3::new(1.0, i as f32 * 0.7 - 6.0, 2.0).normalize();
                let rest = Quat::from_axis_angle(axis, i as f32);
                let turn = shape.turn(value, rest);
                assert!(turn.is_normalized());
                let (top, _) = shape.on_top(rest * turn);
                assert_eq!(top, value, "d{sides}");
            }
        }
    }
}

#[test]
fn turning_keeps_a_die_inside_its_body() {
    for sides in [4, 6, 8, 12, 20] {
        let shape = Shape::get(Kind::new(sides, 1));
        for value in 1..=sides {
            let turn = shape.turn(value, Quat::from_rotation_x(1.0));
            for face in &shape.faces {
                let turned = turn * face.normal;
                let fits = shape.faces.iter().any(|f| f.normal.dot(turned) > 0.999);
                assert!(fits, "d{sides}: a face points where the body has none");
            }
        }
    }
}

#[test]
fn faces_are_numbered_like_real_dice() {
    for sides in [6, 8, 10, 12, 20] {
        let shape = Shape::get(Kind::new(sides, 1));
        let mut numbers = shape.numbers.clone();
        numbers.sort_unstable();
        assert_eq!(numbers, (1..=sides).collect::<Vec<_>>());
        for (face, number) in shape.faces.iter().zip(&shape.numbers) {
            let across = |f: &&Face| f.normal.dot(face.normal) < -0.99;
            let i = shape.faces.iter().position(|f| across(&f)).unwrap();
            assert_eq!(number + shape.numbers[i], sides + 1, "d{sides}");
        }
    }
    let odd = Shape::get(Kind::new(30, 23));
    assert_eq!(odd.numbers[0], 23);
    assert!(odd.numbers.iter().all(|n| (1..=30).contains(n)));
}

#[test]
fn numbers_are_not_mirrored() {
    let shape = Shape::get(Kind::new(8, 1));
    let index = shape.numbers.iter().position(|n| *n == 7).unwrap() as u32;
    let (width, _) = shape.texture_size();
    let mask = shape.numbers_mask();
    let (left, top) = (index % COLUMNS * TILE, index / COLUMNS * TILE);
    // Where the ink is on average, from left to right. A 7 stands on its left.
    let middle = |rows: std::ops::Range<u32>| {
        let (mut sum, mut ink) = (0.0, 0.0);
        for (y, x) in rows.flat_map(|y| (0..TILE).map(move |x| (y, x))) {
            let cover = mask[((top + y) * width + left + x) as usize];
            sum += cover * x as f32;
            ink += cover;
        }
        assert!(ink > 0.0);
        sum / ink
    };
    let rows: Vec<u32> = (0..TILE)
        .filter(|y| (0..TILE).any(|x| mask[((top + y) * width + left + x) as usize] > 0.5))
        .collect();
    let (first, last) = (rows[0], rows[rows.len() - 1]);
    assert!(middle(last - 5..last) < middle(last - 30..last - 25));
    assert!(middle(last - 5..last) < middle(first..first + 5));

    // The texture lies on the die the right way around as well.
    for sides in [4, 6, 8, 10, 12, 20] {
        let mesh = Shape::get(Kind::new(sides, 1)).triangles();
        let faces = mesh.normals.chunks(3).zip(mesh.uvs.chunks(3));
        for (_, uvs) in faces.filter(|(n, _)| n[0] == n[1] && n[1] == n[2]) {
            let [a, b, c] = [0, 1, 2].map(|i| Vec2::from_array(uvs[i]));
            assert!((b - a).perp_dot(c - a) < 0.0, "d{sides}");
        }
    }
}

#[test]
fn a_d100_is_two_d10() {
    let mut tray = tinhorn_core::app::App::with_seed("d100+d6".into(), 7);
    for (value, tens, ones) in [
        (73, "70", "3"),
        (7, "00", "7"),
        (10, "10", "0"),
        (100, "00", "0"),
    ] {
        tray.dice[0].final_value = value;
        let pieces: Vec<Piece> = pieces(&tray.dice).collect();
        let [a, b, d6] = pieces[..] else {
            panic!("{pieces:?}")
        };
        assert_eq!(a.kind.label(a.value), tens, "{value}");
        assert_eq!(b.kind.label(b.value), ones, "{value}");
        assert_eq!((a.die, b.die, d6.die), (0, 0, 1));
        assert_eq!(d6.kind, Kind::new(6, 1));
    }
}
