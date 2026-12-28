//! Chooses how the dice get on the screen: Bevy's picture as an image or as block
//! characters, or the app's own renderer when there is no such picture.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use glam::{Vec2, Vec3};
use ratatui::{
    buffer::Buffer,
    layout::{Rect, Size},
};
use tinhorn_core::physics::DIE_R;
use tinhorn_core::view_math::{Camera, Projection, arena_aspect};

use crate::app::dice::DiceTray;
use crate::app::dice_table::{Surface, Throw};
use crate::dice_scene::{DiceScene, DieView, Piece, View};
use crate::ui::dice_arena;
use crate::ui::dice_image::{self, SharedFiles};

/// Pixels per cell width for block characters, twice what they can show, so
/// that edges are smooth.
const BLOCK_SCALE: u32 = 4;

/// Time between two frames of rolling dice.
const IMAGE_FRAME: Duration = Duration::from_millis(16);
const BLOCK_FRAME: Duration = Duration::from_millis(33);

/// The result of dice that roll over the whole app.
const PANEL: Size = Size::new(64, 7);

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
    /// Not empty for dice over the whole app.
    pieces: Vec<Piece>,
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
    /// Images sent for the dice on the screen, and when the first and last were.
    sent: Option<(u32, Instant, Instant)>,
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
            // Many versions of Windows drop images on the way to the terminal.
            _ if !cfg!(windows) && dice_image::supported(var) => Output::Image,
            _ => Output::Blocks,
        };
        Self {
            output,
            any_adapter: matches!(choice.as_str(), "blocks" | "image"),
            files: SharedFiles::new(var),
            ..Self::default()
        }
    }

    /// Start Bevy in the background for a roll that comes soon. It ends by itself.
    pub fn start(&mut self) {
        if self.output != Output::Simple {
            let any_adapter = self.any_adapter;
            self.scene
                .get_or_insert_with(|| DiceScene::new(any_adapter))
                .start();
        }
    }

    /// How long until [`Self::rest`] has something to do.
    pub fn until_rest(&self) -> Option<Duration> {
        self.scene.as_ref()?.until_rest()
    }

    /// End Bevy some time after the last roll.
    pub fn rest(&mut self) {
        if let Some(scene) = &mut self.scene {
            scene.rest();
        }
    }

    /// Time between two frames of rolling dice.
    pub fn frame(&self) -> Duration {
        match self.output {
            Output::Image if self.uses_bevy() => IMAGE_FRAME,
            _ => BLOCK_FRAME,
        }
    }

    /// Whether the picture on the screen will change without a key press.
    pub fn pending(&self) -> bool {
        self.visible && self.scene.as_ref().is_some_and(DiceScene::pending)
    }

    /// Whether Bevy draws the dice, even if it is still starting.
    pub fn uses_bevy(&self) -> bool {
        self.scene.as_ref().is_some_and(|scene| !scene.failed())
    }

    /// Whether Bevy was tried and does not work.
    pub fn failed(&self) -> bool {
        self.scene.as_ref().is_some_and(DiceScene::failed)
    }

    /// Whether the first picture of a new roll is still on its way.
    pub fn waiting(&self) -> bool {
        self.uses_bevy() && self.scene.as_ref().is_some_and(|s| s.latest().is_none())
    }

    /// The screen, when dice can roll over the whole app: that takes a terminal
    /// that shows images and Bevy, which must not have failed.
    pub fn surface(&mut self) -> Option<Surface> {
        if self.output != Output::Image {
            return None;
        }
        let scene = self.scene.as_mut()?;
        scene.receive();
        if scene.failed() {
            return None;
        }
        let (cells, cell) = cells()?;
        // The last roll can still be on the screen.
        scene.clear();
        let panel = panel(Rect::from((ratatui::layout::Position::ORIGIN, cells)));
        let pixels = |x: u16, y: u16| {
            Vec2::new(
                (u32::from(x) * cell.0) as f32,
                (u32::from(y) * cell.1) as f32,
            )
        };
        Some(Surface {
            size: pixels(cells.width, cells.height),
            panel: (pixels(panel.x, panel.y), pixels(panel.width, panel.height)),
        })
    }

    /// Draw the dice of `throw` over the whole app.
    pub fn render_over(&mut self, dice: &DiceTray, throw: &Throw, area: Rect) {
        self.drawn = true;
        let (Some(scene), Some((cells, cell))) = (&mut self.scene, cells()) else {
            return;
        };
        scene.show(view_over(dice, throw, (cells, cell)));
        scene.receive();
        // A picture of the popup has no pieces.
        let Some(picture) = scene.latest().filter(|p| !p.pieces.is_empty()) else {
            return;
        };
        let rgb = if self.shown == Some((area, picture.serial)) {
            Vec::new()
        } else {
            picture.rgb.clone()
        };
        self.wanted = Some(Wanted {
            area,
            serial: picture.serial,
            rgb,
            size: (picture.width, picture.height),
            pieces: picture.pieces.clone(),
        });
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
            // Until the first picture is here.
            None if self.uses_bevy() => {}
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
                    pieces: Vec::new(),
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
            if let Some((count, first, last)) = self.sent.take() {
                tracing::info!("{count} dice pictures in {:?}", last - first);
            }
        }
        match self.wanted.take() {
            Some(image) => {
                if !image.rgb.is_empty() {
                    let files = self.files.as_mut();
                    match cells() {
                        Some(cells) if !image.pieces.is_empty() => {
                            let Wanted { rgb, pieces, .. } = &image;
                            dice_image::show_pieces(out, rgb, image.size, pieces, cells, files)?;
                        }
                        _ => dice_image::show(out, &image.rgb, image.size, image.area, files)?,
                    }
                    self.shown = Some((image.area, image.serial));
                    let now = Instant::now();
                    let (count, first, _) = self.sent.unwrap_or((0, now, now));
                    self.sent = Some((count + 1, first, now));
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

/// Where the result is while dice roll over the whole app.
pub fn panel(area: Rect) -> Rect {
    let width = PANEL.width.min(area.width);
    let height = PANEL.height.min(area.height);
    Rect::new(area.right() - width, area.bottom() - height, width, height)
}

/// The size of the terminal in cells, and of a cell in pixels.
fn cells() -> Option<(Size, (u32, u32))> {
    let size = crossterm::terminal::window_size().ok()?;
    let width = size.width.checked_div(size.columns)?;
    let height = size.height.checked_div(size.rows)?;
    let cell = (u32::from(width), u32::from(height));
    (width > 0 && height > 0).then_some((Size::new(size.columns, size.rows), cell))
}

/// The dice side by side, seen from above.
fn view_over(dice: &DiceTray, throw: &Throw, (cells, cell): (Size, (u32, u32))) -> View {
    /// Pixels per unit of the scene.
    const UNIT: f32 = 200.0;
    /// So far away that no die is seen from its side.
    const DISTANCE: f32 = 100.0;

    let screen = Vec2::new(
        (u32::from(cells.width) * cell.0) as f32,
        (u32::from(cells.height) * cell.1) as f32,
    );
    let spots = throw.spots(screen);
    // Room for moving a die by part of a pixel.
    let square = 2 * throw.largest().ceil() as u32 + 4;
    let columns = (spots.len() as f32).sqrt().ceil().max(1.0) as u32;
    let rows = (spots.len() as u32).div_ceil(columns).max(1);
    let (width, height) = (columns * square, rows * square);
    let middle = Vec2::new(width as f32, height as f32) / 2.0;

    let mut views = Vec::new();
    let mut pieces = Vec::new();
    let table = crate::dice_scene::shape::pieces(&dice.tray.dice);
    for (i, (spot, piece)) in spots.iter().zip(table).enumerate() {
        let from = (i as u32 % columns * square, i as u32 / columns * square);
        let corner = spot.center - square as f32 / 2.0;
        let to = corner.floor();
        let in_picture = Vec2::new(from.0 as f32, from.1 as f32) + spot.center - to - middle;
        views.push(DieView {
            position: Vec3::new(in_picture.x, 0.0, in_picture.y) / UNIT,
            rotation: spot.rotation,
            radius: spot.radius / UNIT,
            kind: piece.kind,
            color: dice_arena::die_color(&dice.tray.dice[piece.die], dice.finished),
        });
        pieces.push(Piece {
            from,
            to: (to.x as i32, to.y as i32),
            size: square,
            layer: (spot.radius * 8.0) as i32,
        });
    }
    View {
        dice: views,
        camera: Camera {
            position: Vec3::Y * DISTANCE,
            target: Vec3::ZERO,
            up: Vec3::NEG_Z,
            projection: Projection::Perspective {
                fov_y: 2.0 * (middle.y / UNIT / DISTANCE).atan(),
                near: DISTANCE / 2.0,
                far: DISTANCE * 2.0,
            },
        },
        flash: 0.0,
        width,
        height,
        numbers: true,
        pieces,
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
        dice: crate::dice_scene::shape::pieces(&tray.dice)
            .zip(&dice.turns)
            .map(|(piece, turn)| {
                let die = &tray.dice[piece.die];
                DieView {
                    position: piece.center(die, DIE_R),
                    rotation: die.rot * *turn,
                    radius: DIE_R * piece.size(),
                    kind: piece.kind,
                    color: dice_arena::die_color(die, dice.finished),
                }
            })
            .collect(),
        camera: dice_arena::camera(tray, aspect, dice.zoom),
        flash: tray.flash(),
        width: cols * scale,
        height: rows * scale * 2,
        // Block characters are too coarse for them.
        numbers: output == Output::Image,
        pieces: Vec::new(),
    }
}

#[cfg(test)]
#[path = "dice_screen_tests.rs"]
mod tests;
