//! Pictures of the dice in their tray.

mod draw;
mod numerals;
pub mod shape;

use glam::{Quat, Vec3};
use shape::Kind;
use tinhorn_core::view_math::Camera;

pub use draw::draw;

#[derive(Debug, Clone, PartialEq)]
pub struct DieView {
    pub position: Vec3,
    pub rotation: Quat,
    pub kind: Kind,
    /// sRGB, 0 to 1.
    pub color: Vec3,
}

/// Everything that decides what a picture looks like.
#[derive(Debug, Clone)]
pub struct View {
    pub dice: Vec<DieView>,
    pub camera: Camera,
    /// 0 to 1, for a natural 20.
    pub flash: f32,
    pub width: u32,
    pub height: u32,
    /// Whether the faces have numbers.
    pub numbers: bool,
}

impl PartialEq for View {
    fn eq(&self, other: &Self) -> bool {
        self.dice == other.dice
            && self.camera.position == other.camera.position
            && self.camera.target == other.camera.target
            && self.flash == other.flash
            && self.numbers == other.numbers
            && (self.width, self.height) == (other.width, other.height)
    }
}

pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Three bytes per pixel, row by row from the top.
    pub rgb: Vec<u8>,
}
