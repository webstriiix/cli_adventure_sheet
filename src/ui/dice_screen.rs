//! Chooses how the dice get on the screen: as an image, or as block characters in
//! terminals without images.

use std::io::{self, Write};
use std::time::{Duration, Instant};

use ratatui::{buffer::Buffer, layout::Rect};
use tinhorn_core::view_math::arena_aspect;

use crate::app::dice::DiceTray;
use crate::dice_scene::shape::{Kind, Shape};
use crate::dice_scene::{DieView, Picture, View, draw};
use crate::ui::dice_arena;
use crate::ui::dice_image::{self, SharedFiles};

/// Pixels per cell width for block characters, twice what they can show, so
/// that edges are smooth.
const BLOCK_SCALE: u32 = 4;
/// Time between two frames of rolling dice.
const IMAGE_FRAME: Duration = Duration::from_millis(16);
const BLOCK_FRAME: Duration = Duration::from_millis(33);
/// How long one picture of rolling dice may take. The rest of a frame is for the
/// terminal. Slower computers get smaller pictures until the dice stop.
const BUDGET: Duration = Duration::from_millis(12);
/// The size of a picture in eighths of what the terminal can show.
const FULL: u32 = 8;
const SMALLEST: u32 = 4;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Output {
    #[default]
    Blocks,
    Image,
}

/// What was drawn while a popup was open, for the log.
#[derive(Default)]
struct Stats {
    pictures: u32,
    time: Duration,
    longest: Duration,
}

pub struct DiceScreen {
    output: Output,
    /// The last picture and what it shows.
    picture: Option<(View, Picture)>,
    /// Size of the pictures while the dice move, in eighths.
    size: u32,
    /// Seconds that a picture of full size takes, on average.
    cost: f32,
    /// The last picture was smaller than it can be.
    small: bool,
    /// The tray was part of the frame being drawn, here.
    drawn: Option<Rect>,
    /// Where the image on the screen is.
    shown: Option<Rect>,
    /// The last picture is not on the screen yet.
    new: bool,
    /// Where images are handed to the terminal, `None` to send them as text.
    files: Option<SharedFiles>,
    stats: Stats,
}

impl Default for DiceScreen {
    fn default() -> Self {
        Self {
            output: Output::default(),
            picture: None,
            size: FULL,
            cost: 0.0,
            small: false,
            drawn: None,
            shown: None,
            new: false,
            files: None,
            stats: Stats::default(),
        }
    }
}

impl DiceScreen {
    /// What the terminal can show, unless `CAD_DICE` says otherwise.
    pub fn from_env() -> Self {
        let var = |name: &str| std::env::var(name).unwrap_or_default();
        let output = match var("CAD_DICE").as_str() {
            "blocks" => Output::Blocks,
            "image" => Output::Image,
            _ if dice_image::supported(var) => Output::Image,
            _ => Output::Blocks,
        };
        if output == Output::Image {
            // Painting the numbers takes a moment, so do it before the first roll.
            std::thread::spawn(|| {
                for sides in [20, 4, 6, 8, 10, 12] {
                    Shape::get(Kind::new(sides, 1)).paint();
                }
            });
        }
        Self {
            output,
            files: SharedFiles::new(var),
            ..Self::default()
        }
    }

    /// Time between two frames of rolling dice.
    pub fn frame(&self) -> Duration {
        match self.output {
            Output::Image => IMAGE_FRAME,
            Output::Blocks => BLOCK_FRAME,
        }
    }

    /// Whether the dice have stopped but the picture can still get better.
    pub fn pending(&self) -> bool {
        self.small
    }

    /// Draw the tray over `area`.
    pub fn render(&mut self, dice: &DiceTray, area: Rect, buf: &mut Buffer) {
        if area.is_empty() {
            return;
        }
        let moving = dice.animating();
        let size = if moving { self.size } else { FULL };
        let view = view(dice, area, self.output, size);
        if self.picture.as_ref().is_none_or(|(last, _)| *last != view) {
            let start = Instant::now();
            let picture = draw(&view);
            let time = start.elapsed();
            self.stats.pictures += 1;
            self.stats.time += time;
            self.stats.longest = self.stats.longest.max(time);
            if self.output == Output::Image {
                self.adapt(time, size);
            }
            self.picture = Some((view, picture));
            self.new = true;
        }
        self.small = size < FULL;
        self.drawn = Some(area);
        let Some((view, picture)) = &self.picture else {
            return;
        };
        match self.output {
            Output::Image => dice_arena::sparks(&dice.tray, &view.camera, area, buf),
            Output::Blocks => {
                let camera = &view.camera;
                dice_arena::render_picture(&dice.tray, dice.finished, picture, camera, area, buf);
            }
        }
    }

    /// Choose the size of the next picture of moving dice, after one of `size`
    /// took `time`.
    fn adapt(&mut self, time: Duration, size: u32) {
        let whole = FULL as f32;
        let cost = time.as_secs_f32() * (whole / size as f32).powi(2);
        // A single slow picture means little.
        self.cost = if self.cost == 0.0 {
            cost
        } else {
            self.cost * 0.9 + cost * 0.1
        };
        let fits = whole * (BUDGET.as_secs_f32() / self.cost).sqrt();
        // Some way past the next step, so that it does not go back and forth.
        if fits < self.size as f32 || fits > self.size as f32 + 1.3 {
            self.size = (fits as u32).clamp(SMALLEST, FULL);
        } else if fits > whole {
            self.size = FULL;
        }
    }

    /// Put the image of the last `render` on the screen, or take it away when the
    /// popup is gone. Call it after every frame.
    pub fn flush(&mut self, out: &mut impl Write) -> io::Result<()> {
        let Some(area) = self.drawn.take() else {
            if let Some((view, _)) = self.picture.take() {
                let stats = std::mem::take(&mut self.stats);
                tracing::info!(
                    "dice: {} pictures, {:.1?} each, {:.1?} at most, last {}x{}, moving at {}/{FULL}",
                    stats.pictures,
                    stats.time / stats.pictures.max(1),
                    stats.longest,
                    view.width,
                    view.height,
                    self.size,
                );
            }
            self.small = false;
            return match self.shown.take() {
                Some(_) => dice_image::remove(out),
                None => Ok(()),
            };
        };
        if self.output == Output::Image
            && (self.new || self.shown != Some(area))
            && let Some((_, picture)) = &self.picture
        {
            let size = (picture.width, picture.height);
            dice_image::show(out, &picture.rgb, size, area, self.files.as_mut())?;
            self.shown = Some(area);
        }
        self.new = false;
        Ok(())
    }

    /// Clean up before the app ends.
    pub fn close(&mut self, out: &mut impl Write) -> io::Result<()> {
        if let Some(files) = &self.files {
            files.remove();
        }
        match self.shown.take() {
            Some(_) => dice_image::remove(out),
            None => Ok(()),
        }
    }
}

/// `size` is in eighths of the largest picture.
fn view(dice: &DiceTray, area: Rect, output: Output, size: u32) -> View {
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
        width: (cols * scale * size / FULL).max(1),
        height: (rows * scale * 2 * size / FULL).max(1),
        // Block characters are too coarse for them.
        numbers: output == Output::Image,
    }
}

#[cfg(test)]
#[path = "dice_screen_tests.rs"]
mod tests;
