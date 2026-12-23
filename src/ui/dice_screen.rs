//! Chooses how the dice get on the screen: Bevy's picture as an image or as block
//! characters, or the app's own renderer when there is no such picture.

use std::io::{self, Write};
use std::time::Duration;

use ratatui::{buffer::Buffer, layout::Rect};
use tinhorn_core::view_math::arena_aspect;

use crate::app::dice::DiceTray;
use crate::dice_scene::shape::Kind;
use crate::dice_scene::{DiceScene, DieView, View};
use crate::ui::dice_arena;
use crate::ui::dice_image::{self, SharedFiles};

/// Pixels per cell width for block characters, twice what they can show, so
/// that edges are smooth.
const BLOCK_SCALE: u32 = 4;

/// Time between two frames of rolling dice.
const IMAGE_FRAME: Duration = Duration::from_millis(16);
const BLOCK_FRAME: Duration = Duration::from_millis(33);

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
    /// Area and serial of the image on the screen.
    shown: Option<(Rect, u64)>,
    /// Where images are handed to the terminal, `None` to send them as text.
    files: Option<SharedFiles>,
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
            files: SharedFiles::new(var),
            ..Self::default()
        }
    }

    /// Start Bevy in the background, once.
    pub fn start(&mut self) {
        if self.output != Output::Simple && self.scene.is_none() {
            self.scene = Some(DiceScene::start(self.any_adapter));
        }
    }

    /// Time between two frames of rolling dice.
    pub fn frame(&self) -> Duration {
        match self.output {
            Output::Image if self.scene.as_ref().is_some_and(DiceScene::ready) => IMAGE_FRAME,
            _ => BLOCK_FRAME,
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
                let key = (area, picture.serial);
                let rgb = if self.shown == Some(key) {
                    Vec::new()
                } else {
                    picture.rgb.clone()
                };
                self.wanted = Some(Wanted {
                    area,
                    serial: picture.serial,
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
                    let files = self.files.as_mut();
                    dice_image::show(out, &image.rgb, image.size, image.area, files)?;
                    self.shown = Some((image.area, image.serial));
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
        if let Some(files) = &self.files {
            files.remove();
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
            .zip(&dice.turns)
            .map(|(die, turn)| DieView {
                position: die.pos,
                rotation: die.rot * *turn,
                kind: Kind::new(die.sides, die.final_value),
                color: dice_arena::die_color(die, dice.finished),
            })
            .collect(),
        camera: dice_arena::camera(tray, aspect, dice.zoom),
        flash: tray.flash(),
        width: cols * scale,
        height: rows * scale * 2,
        // Block characters are too coarse for them.
        numbers: output == Output::Image,
    }
}

#[cfg(test)]
#[path = "dice_screen_tests.rs"]
mod tests;
