//! What a die looks like: its faces, the numbers on them, and how to turn it so
//! that the value that was rolled ends up on top.
//!
//! The value is drawn before the dice move, so the physics knows nothing about
//! numbers. Where the die comes to rest is known in advance too, which lets the
//! numbers be placed on it before it starts to roll.

use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::{Arc, Mutex, OnceLock};

use glam::{Mat3, Quat, Vec2, Vec3};
use serde::{Deserialize, Serialize};
use tinhorn_core::app::Die;
use tinhorn_core::dice_geom;

use super::numerals::Numeral;

/// How much of a face its rounded edges take.
const BEVEL: f32 = 0.10;
/// Pixels per side of the part of the texture that shows one face.
const TILE: u32 = 160;
/// Tiles per row of the texture.
const COLUMNS: u32 = 5;

/// The look of a die. Dice with an unusual number of sides are cubes that carry
/// the rolled value, so they differ by value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Kind {
    sides: u32,
    odd_value: u32,
    marks: Marks,
}

/// What is written on a die instead of its values from 1 up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Marks {
    Values,
    /// 00 to 90, where 10 is written as 00.
    Tens,
    /// 0 to 9, where 10 is written as 0.
    Ones,
}

impl Kind {
    /// The two d10 that make a d100.
    pub const TENS: Self = Self::d10(Marks::Tens);
    pub const ONES: Self = Self::d10(Marks::Ones);

    const fn d10(marks: Marks) -> Self {
        Self {
            sides: 10,
            odd_value: 0,
            marks,
        }
    }

    pub fn new(sides: u32, value: u32) -> Self {
        let known = matches!(sides, 4 | 6 | 8 | 10 | 12 | 20);
        Self {
            sides,
            odd_value: if known { 0 } else { value },
            marks: Marks::Values,
        }
    }

    pub fn sides(self) -> u32 {
        self.sides
    }

    /// What is written on the face with this value.
    pub fn label(self, value: u32) -> String {
        match self.marks {
            Marks::Values => value.to_string(),
            Marks::Tens => format!("{:02}", value * 10 % 100),
            Marks::Ones => (value % 10).to_string(),
        }
    }
}

struct Face {
    normal: Vec3,
    center: Vec3,
    /// Counterclockwise seen from outside.
    corners: Vec<Vec3>,
    /// Where the top of its number points.
    up: Vec3,
    /// Radius of the largest circle around the center.
    room: f32,
}

impl Face {
    fn new(corners: Vec<Vec3>) -> Self {
        let center = corners.iter().sum::<Vec3>() / corners.len() as f32;
        let normal = (corners[1] - corners[0])
            .cross(corners[2] - corners[0])
            .normalize();
        let room = (0..corners.len())
            .map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
                (center - a).cross(b - a).length() / (b - a).length()
            })
            .fold(f32::MAX, f32::min);
        // To a corner, or to a side of a square.
        let far = |i: usize| corners[i].distance(center);
        let square = corners.len() == 4 && (far(0) - far(1)).abs() < 0.01;
        let top = if square {
            (corners[0] + corners[1]) / 2.0
        } else {
            corners[0]
        };
        Self {
            up: (top - center).normalize(),
            normal,
            center,
            corners,
            room,
        }
    }

    fn right(&self) -> Vec3 {
        self.up.cross(self.normal)
    }
}

pub struct Shape {
    kind: Kind,
    faces: Vec<Face>,
    /// Number on each face; unused for a d4.
    numbers: Vec<u32>,
}

/// Triangles with rounded edges.
pub struct Triangles {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
}

impl Shape {
    pub fn get(kind: Kind) -> Arc<Self> {
        static SHAPES: OnceLock<Mutex<HashMap<Kind, Arc<Shape>>>> = OnceLock::new();
        let mut shapes = SHAPES
            .get_or_init(Mutex::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let shape = shapes.entry(kind);
        shape.or_insert_with(|| Arc::new(Self::new(kind))).clone()
    }

    fn new(kind: Kind) -> Self {
        let faces: Vec<Face> = if kind.sides == 10 {
            kites()
        } else {
            outlines(kind.sides)
        }
        .into_iter()
        .map(Face::new)
        .collect();

        let count = faces.len() as u32;
        let mut numbers = vec![0; faces.len()];
        if kind.odd_value > 0 {
            // The value is on the first face, and others that can come up.
            for (i, number) in numbers.iter_mut().enumerate() {
                let step = i as u32 * (kind.sides / count).max(1);
                *number = (kind.odd_value - 1 + step) % kind.sides.max(1) + 1;
            }
        } else {
            // Opposite faces add up to the same number, as on real dice.
            let mut next = 1;
            for i in 0..faces.len() {
                if numbers[i] > 0 {
                    continue;
                }
                let number = if next % 2 == 1 {
                    next
                } else {
                    count + 1 - next
                };
                numbers[i] = number;
                let across = faces
                    .iter()
                    .position(|f| f.normal.dot(faces[i].normal) < -0.99);
                if let Some(across) = across {
                    numbers[across] = count + 1 - number;
                }
                next += 1;
            }
        }
        Self {
            kind,
            faces,
            numbers,
        }
    }

    /// How to turn the look of the die inside its body, which comes to rest at
    /// `rest`, so that `value` is on top and as upright as possible.
    pub fn turn(&self, value: u32, rest: Quat) -> Quat {
        let up = rest.inverse() * Vec3::Y;
        let away = rest.inverse() * Vec3::NEG_Z;
        let axes = |normal: Vec3, up: Vec3| Mat3::from_cols(up.cross(normal), up, normal);

        if self.kind.sides == 4 {
            // A d4 has a corner on top, and its value next to it on three faces.
            let corners = self.d4_corners();
            let to = corners
                .into_iter()
                .max_by(|a, b| a.dot(up).total_cmp(&b.dot(up)))
                .expect("four corners");
            let from = corners[(value.clamp(1, 4) - 1) as usize];
            let frame = |corner: Vec3, other: Vec3| {
                axes(corner.normalize(), other.reject_from(corner).normalize())
            };
            let other = |corner: Vec3| corners.into_iter().find(|c| *c != corner);
            let (Some(a), Some(b)) = (other(from), other(to)) else {
                return Quat::IDENTITY;
            };
            return Quat::from_mat3(&(frame(to, b) * frame(from, a).transpose()));
        }

        let Some(from) = self.numbers.iter().position(|n| *n == value) else {
            return Quat::IDENTITY;
        };
        let from = &self.faces[from];
        let turned = |normal: Vec3, top: Vec3| {
            Quat::from_mat3(&(axes(normal, top) * axes(from.normal, from.up).transpose()))
        };
        if self.kind.sides == 10 {
            // The body is a different solid, which lies on a face but has an edge
            // on top. The faces of a real d10 are opposite each other, so it
            // lies flat with its face straight up.
            return turned(up, away.reject_from(up).normalize());
        }
        let to = self
            .faces
            .iter()
            .max_by(|a, b| a.normal.dot(up).total_cmp(&b.normal.dot(up)))
            .expect("a die has faces");
        let sides = to.corners.len();
        (0..sides)
            .map(|i| Quat::from_axis_angle(to.normal, 2.0 * PI * i as f32 / sides as f32) * to.up)
            .max_by(|a, b| a.dot(away).total_cmp(&b.dot(away)))
            .map_or(Quat::IDENTITY, |top| turned(to.normal, top))
    }

    fn d4_corners(&self) -> [Vec3; 4] {
        let mut corners: Vec<Vec3> = Vec::new();
        for corner in self.faces.iter().flat_map(|f| &f.corners) {
            if !corners.iter().any(|c| c.distance(*corner) < 0.01) {
                corners.push(*corner);
            }
        }
        [corners[0], corners[1], corners[2], corners[3]]
    }

    /// Distance from the center of a face that the texture covers.
    fn reach(&self) -> f32 {
        let all = self.faces.iter();
        all.flat_map(|f| f.corners.iter().map(|c| c.distance(f.center)))
            .fold(0.0, f32::max)
    }

    pub fn triangles(&self) -> Triangles {
        let mut out = Triangles {
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
        };
        let reach = self.reach();
        let rows = (self.faces.len() as u32).div_ceil(COLUMNS);
        // Every face shrinks, and the gaps are closed with strips whose normals
        // change from one face to the next.
        let shrunk = |face: &Face, corner: Vec3| corner.lerp(face.center, BEVEL);
        let uv = |index: usize, point: Vec3| {
            let face = &self.faces[index];
            let offset = point - face.center;
            let inside = Vec2::new(offset.dot(face.right()), -offset.dot(face.up)) / reach;
            let tile = Vec2::new(
                (index as u32 % COLUMNS) as f32,
                (index as u32 / COLUMNS) as f32,
            );
            ((tile + 0.5 + inside * 0.48) / Vec2::new(COLUMNS as f32, rows as f32)).to_array()
        };
        let mut triangle = |points: [(usize, Vec3); 3]| {
            let [a, b, c] = points.map(|(_, p)| p);
            let outward = (b - a).cross(c - a).dot(a + b + c) > 0.0;
            let order = if outward { [0, 1, 2] } else { [0, 2, 1] };
            for i in order {
                let (face, point) = points[i];
                out.positions.push(point.to_array());
                out.normals.push(self.faces[face].normal.to_array());
                out.uvs.push(uv(face, point));
            }
        };
        let same = |a: Vec3, b: Vec3| a.distance(b) < 0.01;

        for (i, face) in self.faces.iter().enumerate() {
            let inner: Vec<Vec3> = face.corners.iter().map(|c| shrunk(face, *c)).collect();
            for k in 1..inner.len() - 1 {
                triangle([(i, inner[0]), (i, inner[k]), (i, inner[k + 1])]);
            }
            for (k, &a) in face.corners.iter().enumerate() {
                let b = face.corners[(k + 1) % face.corners.len()];
                for (j, other) in self.faces.iter().enumerate().skip(i + 1) {
                    let shares = |p: Vec3| other.corners.iter().any(|c| same(*c, p));
                    if shares(a) && shares(b) {
                        let (a1, b1) = (shrunk(face, a), shrunk(face, b));
                        let (a2, b2) = (shrunk(other, a), shrunk(other, b));
                        triangle([(i, a1), (i, b1), (j, b2)]);
                        triangle([(i, a1), (j, b2), (j, a2)]);
                    }
                }
            }
        }

        // The corners, where three or more faces meet.
        let mut corners: Vec<Vec3> = Vec::new();
        for corner in self.faces.iter().flat_map(|f| &f.corners) {
            if corners.iter().any(|c| same(*c, *corner)) {
                continue;
            }
            corners.push(*corner);
            let axis = corner.normalize();
            let side = axis.any_orthonormal_vector();
            let mut around: Vec<(usize, Vec3)> = self
                .faces
                .iter()
                .enumerate()
                .filter(|(_, f)| f.corners.iter().any(|c| same(*c, *corner)))
                .map(|(i, f)| (i, shrunk(f, *corner)))
                .collect();
            let angle = |p: Vec3| p.dot(axis.cross(side)).atan2(p.dot(side));
            around.sort_by(|a, b| angle(a.1).total_cmp(&angle(b.1)));
            for k in 1..around.len().saturating_sub(1) {
                triangle([around[0], around[k], around[k + 1]]);
            }
        }
        out
    }

    /// Size of the texture in pixels.
    pub fn texture_size(&self) -> (u32, u32) {
        let rows = (self.faces.len() as u32).div_ceil(COLUMNS);
        (TILE * COLUMNS, TILE * rows)
    }

    /// How much of each pixel of the texture a number covers, 0 to 1.
    pub fn numbers_mask(&self) -> Vec<f32> {
        let (width, height) = self.texture_size();
        let mut mask = vec![0.0f32; (width * height) as usize];
        let reach = self.reach();
        let d4 = (self.kind.sides == 4).then(|| self.d4_corners());
        for (index, face) in self.faces.iter().enumerate() {
            // (number, center, direction of its top, height), on the face.
            let mut labels = Vec::new();
            if let Some(corners) = d4 {
                for (i, corner) in corners.iter().enumerate() {
                    let out = *corner - face.center;
                    if out.dot(face.normal).abs() < 0.01 {
                        let flat = Vec2::new(out.dot(face.right()), -out.dot(face.up));
                        labels.push((
                            i as u32 + 1,
                            flat * 0.48,
                            flat.normalize(),
                            0.62 * face.room,
                        ));
                    }
                }
            } else {
                let size = match face.corners.len() {
                    3 => 0.92,
                    4 if self.kind.sides == 10 => 0.95,
                    _ => 1.05,
                };
                labels.push((
                    self.numbers[index],
                    Vec2::ZERO,
                    Vec2::NEG_Y,
                    size * face.room,
                ));
            }
            let origin = (index as u32 % COLUMNS * TILE, index as u32 / COLUMNS * TILE);
            for (number, center, top, size) in labels {
                let numeral = Numeral::new(&self.kind.label(number));
                let size = size.min(1.25 * face.room / (2.0 * numeral.half_width));
                // Pixels per unit of the number.
                let pixels = size / reach * 0.48 * TILE as f32;
                for y in 0..TILE {
                    for x in 0..TILE {
                        let tile = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) / TILE as f32;
                        let point = ((tile - 0.5) / 0.48 * reach - center) / size;
                        // Undo the rotation of the number.
                        let point = Vec2::new(point.dot(top.perp()), -point.dot(top));
                        let cover = (0.5 - numeral.distance(point) * pixels).clamp(0.0, 1.0);
                        let i = ((origin.1 + y) * width + origin.0 + x) as usize;
                        mask[i] = mask[i].max(cover);
                    }
                }
            }
        }
        mask
    }

    /// `rotation` turned a little further, until a face (or the corner of a d4)
    /// points straight up.
    pub fn flat(&self, rotation: Quat) -> Quat {
        let tops: Vec<Vec3> = if self.kind.sides == 4 {
            self.d4_corners().into()
        } else {
            self.faces.iter().map(|f| f.normal).collect()
        };
        let top = tops
            .into_iter()
            .map(|top| rotation * top.normalize())
            .max_by(|a, b| a.y.total_cmp(&b.y))
            .expect("a die has faces");
        Quat::from_rotation_arc(top, Vec3::Y) * rotation
    }

    /// The number on top, and the height of its direction: 1 is straight up.
    pub fn on_top(&self, rotation: Quat) -> (u32, f32) {
        let height = |v: Vec3| (rotation * v.normalize()).y;
        if self.kind.sides == 4 {
            let tops = self.d4_corners().map(height);
            let best = (0..4).max_by(|a, b| tops[*a].total_cmp(&tops[*b])).unwrap();
            return (best as u32 + 1, tops[best]);
        }
        let faces = self.faces.iter().zip(&self.numbers);
        faces
            .map(|(f, n)| (*n, height(f.normal)))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap()
    }
}

/// A die as it lies on the table. A d100 is two of them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Piece {
    pub kind: Kind,
    /// The value of the face on top.
    pub value: u32,
    /// Its place in the tray.
    pub die: usize,
    /// -1 and 1 for the left and right one of two, 0 for a die of its own.
    pub side: f32,
}

impl Piece {
    /// Radius of a piece in the tray, where two of them share the place of one die.
    pub fn size(&self) -> f32 {
        if self.side == 0.0 { 1.0 } else { 0.7 }
    }

    /// Center of a piece in the tray, for dice of this radius.
    pub fn center(&self, die: &Die, radius: f32) -> Vec3 {
        die.pos + Vec3::X * self.side * self.size() * radius
    }
}

/// What lies on the table for the dice of a tray, in the same order.
pub fn pieces(dice: &[Die]) -> impl Iterator<Item = Piece> {
    dice.iter().enumerate().flat_map(|(die, rolled)| {
        let value = rolled.final_value;
        let piece = |kind, value, side| Piece {
            kind,
            value,
            die,
            side,
        };
        // A 10 on these is written as 0, so 00 and 0 is 100.
        let digit = |digit: u32| if digit == 0 { 10 } else { digit };
        if rolled.sides == 100 {
            vec![
                piece(Kind::TENS, digit(value / 10 % 10), -1.0),
                piece(Kind::ONES, digit(value % 10), 1.0),
            ]
        } else {
            vec![piece(Kind::new(rolled.sides, value), value, 0.0)]
        }
    })
}

/// The corners of each face of the solid that the physics rolls.
fn outlines(sides: u32) -> Vec<Vec<Vec3>> {
    let mesh = dice_geom::mesh_for(sides);
    let mut faces: Vec<(Vec3, Vec<Vec3>)> = Vec::new();
    for vertex in &mesh.vertices {
        match faces.last_mut() {
            Some((normal, corners)) if normal.dot(vertex.normal) > 0.999 => {
                corners.push(vertex.position);
            }
            _ => faces.push((vertex.normal, vec![vertex.position])),
        }
    }
    faces.into_iter().map(|(_, corners)| corners).collect()
}

/// A d10 with kites as faces. Lying on a face it is as high as the body that the
/// physics rolls.
fn kites() -> Vec<Vec<Vec3>> {
    let tip = 1.05;
    // Keeps the four corners of a kite in one plane.
    let zigzag = tip * (1.0 - (PI / 5.0).cos()) / (1.0 + (PI / 5.0).cos());
    let ring = |i: usize| {
        let angle = i as f32 * PI / 5.0;
        let z = if i.is_multiple_of(2) { zigzag } else { -zigzag };
        Vec3::new(angle.cos(), angle.sin(), z)
    };
    let mut faces = Vec::new();
    for i in 0..5 {
        let (upper, lower) = (2 * i, 2 * i + 1);
        // The number stands on the tip, so that it has the wide end above it.
        faces.push(vec![
            ring(upper + 1),
            ring(upper + 2),
            Vec3::Z * tip,
            ring(upper),
        ]);
        faces.push(vec![
            ring(lower + 1),
            ring(lower),
            Vec3::NEG_Z * tip,
            ring(lower + 2),
        ]);
    }
    let height = |faces: &[Vec<Vec3>]| {
        let face = Face::new(faces[0].clone());
        face.normal.dot(face.center).abs()
    };
    let scale = height(&outlines(10)) / height(&faces);
    for corner in faces.iter_mut().flatten() {
        *corner *= scale;
    }
    faces
}

#[cfg(test)]
#[path = "shape_tests.rs"]
mod tests;
