//! Numbers drawn from strokes, so that they stay smooth at any size.

use std::f32::consts::{PI, TAU};

use glam::Vec2;

/// Width of a digit when it is 1 high.
const WIDTH: f32 = 0.56;
/// Space between two digits.
const GAP: f32 = 0.26;
/// Half the width of a stroke.
const STROKE: f32 = 0.085;

/// Part of an ellipse as points. Angles go clockwise from the right.
fn arc(center: (f32, f32), radius: (f32, f32), from: f32, to: f32) -> Vec<Vec2> {
    (0..=20)
        .map(|i| {
            let angle = from + (to - from) * i as f32 / 20.0;
            let (sin, cos) = angle.sin_cos();
            Vec2::new(center.0 + radius.0 * cos, center.1 + radius.1 * sin)
        })
        .collect()
}

fn line(points: &[(f32, f32)]) -> Vec<Vec2> {
    points.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
}

/// The strokes of a digit, in a box `WIDTH` wide and 1 high, y down.
fn digit(digit: u32) -> Vec<Vec<Vec2>> {
    match digit {
        0 => vec![arc((0.28, 0.5), (0.28, 0.5), 0.0, TAU)],
        1 => vec![line(&[(0.08, 0.2), (0.34, 0.0), (0.34, 1.0)])],
        2 => {
            let mut top = arc((0.28, 0.28), (0.28, 0.28), PI, TAU + 0.6);
            top.extend(line(&[(0.0, 1.0), (0.56, 1.0)]));
            vec![top]
        }
        3 => vec![
            arc((0.26, 0.25), (0.26, 0.25), 1.1 * PI, TAU + PI / 2.0),
            arc((0.26, 0.74), (0.30, 0.26), -PI / 2.0, 0.9 * PI),
        ],
        4 => vec![line(&[(0.42, 1.0), (0.42, 0.0), (0.0, 0.7), (0.56, 0.7)])],
        5 => {
            let mut bowl = line(&[(0.5, 0.0), (0.08, 0.0), (0.04, 0.44)]);
            bowl.extend(arc((0.25, 0.68), (0.31, 0.32), -0.72 * PI, 0.8 * PI));
            vec![bowl]
        }
        6 => vec![
            arc((0.28, 0.69), (0.28, 0.31), 0.0, TAU),
            arc((0.50, 0.69), (0.50, 0.69), PI, 1.48 * PI),
        ],
        7 => vec![line(&[(0.0, 0.0), (0.56, 0.0), (0.18, 1.0)])],
        8 => vec![
            arc((0.28, 0.24), (0.24, 0.24), 0.0, TAU),
            arc((0.28, 0.74), (0.28, 0.26), 0.0, TAU),
        ],
        // A 6 upside down.
        _ => digit_turned(6),
    }
}

fn digit_turned(of: u32) -> Vec<Vec<Vec2>> {
    let turn = |p: Vec2| Vec2::new(WIDTH, 1.0) - p;
    let strokes = digit(of).into_iter();
    strokes.map(|s| s.into_iter().map(turn).collect()).collect()
}

/// A number, 1 high and centered on the origin, y down.
pub struct Numeral {
    strokes: Vec<Vec<Vec2>>,
    pub half_width: f32,
}

impl Numeral {
    pub fn new(number: u32) -> Self {
        let digits: Vec<u32> = number
            .to_string()
            .chars()
            .filter_map(|c| c.to_digit(10))
            .collect();
        let half_width = (digits.len() as f32 * (WIDTH + GAP) - GAP) / 2.0;
        let mut strokes = Vec::new();
        for (i, d) in digits.iter().enumerate() {
            let corner = Vec2::new(i as f32 * (WIDTH + GAP) - half_width, -0.5);
            for stroke in digit(*d) {
                strokes.push(stroke.into_iter().map(|p| p + corner).collect());
            }
        }
        // Like on real dice, a line tells these two apart.
        if matches!(number, 6 | 9) {
            strokes.push(vec![Vec2::new(-0.26, 0.76), Vec2::new(0.26, 0.76)]);
        }
        Self {
            strokes,
            half_width,
        }
    }

    /// Distance from a point to the edge of the number, negative inside.
    pub fn distance(&self, point: Vec2) -> f32 {
        let to_line = |ends: &[Vec2]| {
            let along = ends[1] - ends[0];
            let t = (point - ends[0]).dot(along) / along.length_squared().max(1e-9);
            point.distance(ends[0] + along * t.clamp(0.0, 1.0))
        };
        self.strokes
            .iter()
            .flat_map(|s| s.windows(2))
            .map(to_line)
            .fold(f32::MAX, f32::min)
            - STROKE
    }
}
