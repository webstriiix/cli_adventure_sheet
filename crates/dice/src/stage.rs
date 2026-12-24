//! Dice that drop in for a show: they tumble, bounce twice, and stop side by side
//! with the values that were rolled facing the eye. Nothing is simulated.

use glam::{Quat, Vec2, Vec3};
use tinhorn_core::app::Die;

use crate::pieces;
use crate::shape::Shape;
use crate::table::{STEP, Spot};

/// Seconds until a die stops turning.
const TUMBLE: f32 = 0.95;
/// Seconds between one die and the next, and the most that all of them wait.
const APART: f32 = 0.055;
const LONGEST_WAIT: f32 = 0.6;
/// The part of the screen for the dice, from its center.
const MIDDLE: f32 = 0.445;
const AREA: Vec2 = Vec2::new(0.94, 0.33);
/// Radius of a single die, as a part of the width and of the height.
const LARGEST: (f32, f32) = (0.30, 0.14);
/// Room for a die, in radii.
const ROOM: f32 = 2.12;

/// Where the dice are in every step, on a screen of this size in pixels.
pub fn frames(dice: &[Die], size: Vec2) -> Vec<Vec<Spot>> {
    let ends: Vec<Quat> = pieces(dice)
        .map(|piece| Shape::get(piece.kind).show(piece.value))
        .collect();
    let widths: Vec<f32> = pieces(dice)
        .zip(&ends)
        .map(|(piece, end)| Shape::get(piece.kind).width(*end))
        .collect();
    let (radius, centers) = places(ends.len(), size);
    let apart = APART.min(LONGEST_WAIT / ends.len().max(1) as f32);
    let time = TUMBLE + apart * ends.len().saturating_sub(1) as f32;
    let last = (time / STEP).ceil() as usize;
    (0..=last)
        .map(|step| {
            let now = step as f32 * STEP;
            (0..ends.len())
                .map(|i| {
                    let part = ((now - apart * i as f32) / TUMBLE).clamp(0.0, 1.0);
                    // The first one comes from the left, the next from the right.
                    let side = if i % 2 == 0 { 1.0 } else { -1.0 };
                    let (away, scale) = bounce(part * TUMBLE / 0.9);
                    let left = (1.0 - part).powf(2.2);
                    let turn = Quat::from_axis_angle(Vec3::NEG_Z, left * 8.0 * side)
                        * Quat::from_rotation_x(left * 11.0);
                    Spot {
                        center: centers[i] + away * Vec2::new(side, 1.0) * size.x,
                        radius: radius / widths[i] * scale,
                        height: 1.0 + (1.0 - part) * 3.0,
                        rotation: turn * ends[i],
                    }
                })
                .collect()
        })
        .collect()
}

/// How far a die is from its place, in screen widths, and its size. It falls in,
/// and bounces high and then low.
fn bounce(time: f32) -> (Vec2, f32) {
    let between = |from: f32, to: f32| (time - from) / (to - from);
    // Falling gets faster, and rising slower.
    let fall = |part: f32| 1.0 - part * part;
    let rise = |part: f32| 1.0 - (1.0 - part) * (1.0 - part);
    let up = |height: f32| Vec2::new(0.0, -height);
    match time {
        ..0.4 => {
            let left = fall(between(0.0, 0.4));
            (Vec2::new(-0.62, -1.08) * left, 1.0 - 0.4 * left)
        }
        ..0.6 => {
            let high = rise(between(0.4, 0.6));
            (up(0.23 * high), 1.0 + 0.06 * high)
        }
        ..0.8 => {
            let high = fall(between(0.6, 0.8));
            (up(0.23 * high), 1.0 + 0.06 * high)
        }
        ..0.9 => (up(0.036 * rise(between(0.8, 0.9))), 1.0),
        ..1.0 => (up(0.036 * fall(between(0.9, 1.0))), 1.0),
        _ => (Vec2::ZERO, 1.0),
    }
}

/// Radius of the dice, and where they stop: in the rows that leave them largest.
fn places(count: usize, size: Vec2) -> (f32, Vec<Vec2>) {
    let largest = (size.x * LARGEST.0).min(size.y * LARGEST.1);
    let area = size * AREA;
    let (radius, columns) = (1..=count.max(1))
        .map(|columns| {
            let room = Vec2::new(columns as f32, count.div_ceil(columns).max(1) as f32) * ROOM;
            ((area / room).min_element().min(largest), columns)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((largest, 1));
    let rows = count.div_ceil(columns);
    let middle = size * Vec2::new(0.5, MIDDLE);
    let centers = (0..count).map(|i| {
        let row = i / columns;
        let in_row = columns.min(count - row * columns);
        let from_middle = Vec2::new(
            (i % columns) as f32 - (in_row - 1) as f32 / 2.0,
            row as f32 - (rows - 1) as f32 / 2.0,
        );
        middle + from_middle * ROOM * radius
    });
    (radius, centers.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rolled;

    #[test]
    fn the_dice_stop_with_their_values_to_the_eye() {
        let size = Vec2::new(412.0, 880.0);
        for expr in ["d20+3", "2d20kh1", "d100", "d4+d6+d8+d10+d12+d3", "40d6"] {
            for seed in 0..10 {
                let tray = Rolled::new(expr.into(), seed).tray;
                let frames = frames(&tray.dice, size);
                let seconds = frames.len() as f32 * STEP;
                assert!((0.9..1.6).contains(&seconds), "{expr}: {seconds} s");
                let rest = frames.last().unwrap();
                assert_eq!(rest.len(), pieces(&tray.dice).count());
                for (i, (spot, piece)) in rest.iter().zip(pieces(&tray.dice)).enumerate() {
                    let shape = Shape::get(piece.kind);
                    let (top, height) = shape.on_top(spot.rotation);
                    assert_eq!(top, piece.value, "{expr}");
                    // The value of a d4 is at a corner, and its front faces the eye.
                    let least = if piece.kind.sides() == 4 { 0.6 } else { 0.94 };
                    assert!(height > least, "{expr}: {height}");
                    let reach = spot.radius * shape.width(spot.rotation);
                    let edge = spot.center.min(size - spot.center).min_element();
                    assert!(edge > reach, "{expr}: {spot:?}");
                    for other in &rest[..i] {
                        let apart = other.center.distance(spot.center);
                        assert!(apart > reach * 2.0, "{expr}: {apart}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_single_die_is_large_and_in_the_middle() {
        let tray = Rolled::new("d20".into(), 1).tray;
        let frames = frames(&tray.dice, Vec2::new(400.0, 900.0));
        let (first, rest) = (frames[0][0], frames[frames.len() - 1][0]);
        assert!(first.center.x < 0.0, "{first:?}");
        assert!(first.center.distance(rest.center) > 400.0);
        assert_eq!(rest.center, Vec2::new(200.0, 900.0 * MIDDLE));
        let width =
            rest.radius * Shape::get(pieces(&tray.dice).next().unwrap().kind).width(rest.rotation);
        assert!((width - 120.0).abs() < 0.1, "{width}");
    }
}
