//! Chooses how the dice get on the screen: Bevy's picture as an image or as block
//! characters, or the app's own renderer when there is no such picture.

use std::io::{self, Write};
use std::path::PathBuf;

use glam::Vec2;
use ratatui::{buffer::Buffer, layout::Rect};
use tinhorn_core::physics::DIE_R;
use tinhorn_core::view_math::{Projection, arena_aspect, project_to_cell};

use crate::app::dice::DiceTray;
use crate::dice_scene::{DiceScene, DieView, Picture, View};
use crate::ui::{dice_arena, dice_image};

/// Pixels per cell width for block characters, twice what they can show, so
/// that edges are smooth.
const BLOCK_SCALE: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Output {
    /// Never start Bevy.
    #[default]
    Simple,
    Blocks,
    Image,
}

/// An image that belongs on the screen once the text is drawn.
struct Wanted {
    area: Rect,
    serial: u64,
    finished: bool,
    /// Empty when this image is on the screen already.
    rgb: Vec<u8>,
    size: (u32, u32),
}

#[derive(Default)]
pub struct DiceScreen {
    output: Output,
    /// Also use a graphics driver without a GPU.
    any_adapter: bool,
    scene: Option<DiceScene>,
    /// The tray was part of the frame being drawn.
    drawn: bool,
    /// The tray was part of the last finished frame.
    visible: bool,
    wanted: Option<Wanted>,
    /// Area, serial and finished flag of the image on the screen.
    shown: Option<(Rect, u64, bool)>,
    /// Where images are handed to the terminal, `None` to send them as text.
    file: Option<PathBuf>,
}

impl DiceScreen {
    /// What the terminal can show, unless `CAD_DICE` says otherwise.
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let choice = var("CAD_DICE");
        let output = match choice.as_str() {
            "simple" => Output::Simple,
            "blocks" => Output::Blocks,
            "image" => Output::Image,
            _ if dice_image::supported(var) => Output::Image,
            _ => Output::Blocks,
        };
        Self {
            output,
            any_adapter: matches!(choice.as_str(), "blocks" | "image"),
            file: dice_image::shared_file(var),
            ..Self::default()
        }
    }

    /// Start Bevy in the background, once.
    pub fn start(&mut self) {
        if self.output != Output::Simple && self.scene.is_none() {
            self.scene = Some(DiceScene::start(self.any_adapter));
        }
    }

    /// Whether the picture on the screen will change without a key press.
    pub fn pending(&self) -> bool {
        self.visible && self.scene.as_ref().is_some_and(DiceScene::pending)
    }

    /// Draw the tray over `area`.
    pub fn render(&mut self, dice: &DiceTray, area: Rect, buf: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        if let Some(scene) = &mut self.scene {
            scene.show(view(dice, area, self.output));
            scene.receive();
        }
        let picture = self.scene.as_ref().and_then(DiceScene::latest);
        self.drawn = true;
        match picture {
            // For a frame after the popup opens.
            None if self.scene.as_ref().is_some_and(DiceScene::ready) => {}
            None => dice_arena::render(&dice.tray, dice.finished, dice.zoom, area, buf),
            Some(picture) if self.output == Output::Image => {
                let key = (area, picture.serial, dice.finished);
                let rgb = if self.shown == Some(key) {
                    Vec::new()
                } else {
                    with_values(dice, picture)
                };
                self.wanted = Some(Wanted {
                    area,
                    serial: picture.serial,
                    finished: dice.finished,
                    rgb,
                    size: (picture.width, picture.height),
                });
                dice_arena::sparks(&dice.tray, &picture.camera, area, buf);
            }
            Some(picture) => {
                dice_arena::render_picture(&dice.tray, dice.finished, picture, area, buf);
            }
        }
    }

    /// Put the image of the last `render` on the screen, or take it away when the
    /// popup is gone. Call it after every frame.
    pub fn flush(&mut self, out: &mut impl Write) -> io::Result<()> {
        let was_visible = std::mem::replace(&mut self.visible, std::mem::take(&mut self.drawn));
        if was_visible
            && !self.visible
            && let Some(scene) = &mut self.scene
        {
            scene.clear();
        }
        match self.wanted.take() {
            Some(image) => {
                if !image.rgb.is_empty() {
                    let file = self.file.as_deref();
                    dice_image::show(out, &image.rgb, image.size, image.area, file)?;
                    self.shown = Some((image.area, image.serial, image.finished));
                }
            }
            None if self.shown.take().is_some() => dice_image::remove(out)?,
            None => {}
        }
        Ok(())
    }

    /// Clean up before the app ends.
    pub fn close(&mut self, out: &mut impl Write) -> io::Result<()> {
        self.scene = None;
        if let Some(file) = &self.file {
            let _ = std::fs::remove_file(file);
        }
        if self.shown.take().is_some() {
            dice_image::remove(out)?;
        }
        Ok(())
    }
}

fn view(dice: &DiceTray, area: Rect, output: Output) -> View {
    let tray = &dice.tray;
    let (cols, rows) = (u32::from(area.width), u32::from(area.height));
    // A cell is taken to be twice as high as wide, like everywhere in tinhorn.
    let scale = match output {
        Output::Image => dice_image::scale(cols),
        _ => BLOCK_SCALE,
    };
    let aspect = arena_aspect(cols as f32, rows as f32);
    View {
        dice: tray
            .dice
            .iter()
            .map(|die| DieView {
                position: die.pos,
                rotation: die.rot,
                sides: die.sides,
                color: dice_arena::die_color(die, dice.finished),
            })
            .collect(),
        camera: dice_arena::camera(tray, aspect, dice.zoom),
        flash: tray.flash(),
        width: cols * scale,
        height: rows * scale * 2,
    }
}

/// The picture with the value of each die written on it.
fn with_values(dice: &DiceTray, picture: &Picture) -> Vec<u8> {
    let mut rgb = picture.rgb.clone();
    if !dice.finished {
        return rgb;
    }
    let (width, height) = (picture.width as f32, picture.height as f32);
    let Projection::Perspective { fov_y, .. } = picture.camera.projection;
    for die in &dice.tray.dice {
        // Half as many rows as pixels, because a cell is twice as high as wide.
        let Some((x, y)) = project_to_cell(&picture.camera, die.pos, width, height / 2.0) else {
            continue;
        };
        let away = (die.pos - picture.camera.position).length();
        let radius = DIE_R / (away * (fov_y / 2.0).tan()) * height / 2.0;
        dice_image::write_number(
            &mut rgb,
            picture.width as usize,
            Vec2::new(x, y * 2.0),
            radius,
            die.final_value,
            dice_arena::ink(die),
        );
    }
    rgb
}

#[cfg(test)]
#[path = "dice_screen_tests.rs"]
mod tests;
