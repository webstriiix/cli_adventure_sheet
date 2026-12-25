//! A roll of the 3D dice, ready to be played back by `assets/dice.js`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use adventure_sheet_core::sheet::dice::RollRequest;
use adventure_sheet_dice::shape::{Kind, Shape};
use adventure_sheet_dice::table::{STEP, Spot, Surface, Throw};
use adventure_sheet_dice::{self as dice, Part, Rolled, stage};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use glam::Vec2;
use serde::Deserialize;
use serde_json::{Value, json};
use uuid::Uuid;

/// Bright enough for dark numbers, such as the orange die.
const BRIGHT: f32 = 0.5;

/// How much of a face of a paper die its lines take.
const LINE: f32 = 0.055;
/// Size of the numbers on a paper die, as parts of the largest circle on a face:
/// on the sides, and on the one that faces the eye.
const WRITING: [f32; 2] = [0.95, 1.5];
/// The same for a d10, whose faces get narrow.
const WRITING_D10: [f32; 2] = [0.95, 1.2];
/// Size of a number in its tile of the texture.
const WRITTEN: f32 = 0.6;

/// How a theme shows the dice.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiceShow {
    /// Solid dice roll over the screen like over a table.
    Table,
    /// Large dice of paper tumble in and turn their values to the player. The style
    /// sheet gives them their colors.
    Stage,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Dice {
    /// A number of its own for every roll.
    pub serial: u64,
    pub request: RollRequest,
    pub total: i32,
    /// "17 + 3 = 20"
    pub sum: Vec<Part>,
    /// The d20 that counts, without modifiers.
    pub natural: Option<u32>,
    /// What the roll changed on the sheet. `None` until the dice lie still.
    pub effect: Option<String>,
    /// The way of the dice over the table, for the page.
    pub throw: Arc<str>,
}

impl Dice {
    /// Roll on a part of the screen with this size in pixels.
    pub fn roll(request: RollRequest, size: (f32, f32), show: DiceShow, serial: u64) -> Self {
        let seed = Uuid::new_v4().as_u64_pair().0;
        let Rolled { tray, thrown } = Rolled::new(request.expr(), seed);
        let size = Vec2::new(size.0.max(100.0), size.1.max(100.0));
        let steps: Vec<Vec<Spot>> = match show {
            DiceShow::Table => {
                let panel = (Vec2::ZERO, Vec2::ZERO);
                let surface = Surface { size, panel };
                let throw = Throw::new(&tray.dice, thrown, surface, seed);
                throw.frames().collect()
            }
            DiceShow::Stage => stage::frames(&tray.dice, size),
        };
        let natural = request.is_d20().then(|| dice::natural(&tray)).flatten();
        let looks: Vec<_> = dice::pieces(&tray.dice)
            .map(|piece| {
                let (kind, die) = (piece.kind, &tray.dice[piece.die]);
                // Drawn now, so that the page does not wait for it later.
                look(kind, show);
                let color = dice::color(die, false);
                json!({
                    "look": look_name(kind, show),
                    "color": color.to_array(),
                    "ink": if color.dot(glam::Vec3::new(0.3, 0.59, 0.11)) > BRIGHT { 0.04 } else { 1.0 },
                    "rest": dice::color(die, true).to_array(),
                    "kept": die.kept,
                })
            })
            .collect();
        let frames = steps.iter().flat_map(|spots| frame(spots, looks.len()));
        let throw = json!({
            "serial": serial,
            "step": STEP,
            "size": size.to_array(),
            "paper": show == DiceShow::Stage,
            "natural": natural,
            "dice": looks,
            "frames": packed(frames),
        });
        Self {
            serial,
            total: tray.total(),
            sum: dice::sum(&tray),
            natural,
            request,
            effect: None,
            throw: throw.to_string().into(),
        }
    }

    /// The roll in one line.
    pub fn summary(&self) -> String {
        let effect = self.effect.as_deref().unwrap_or_default();
        format!("{}: {}. {effect}", self.request.title, self.total)
            .trim_end()
            .to_string()
    }
}

/// Eight numbers per die. Dice that are not on the table yet have no size.
fn frame(spots: &[Spot], dice: usize) -> Vec<f32> {
    let mut numbers: Vec<f32> = spots
        .iter()
        .flat_map(|spot| {
            let [x, y, z, w] = spot.rotation.to_array();
            let Vec2 { x: left, y: top } = spot.center;
            [left, top, spot.radius, spot.height, x, y, z, w]
        })
        .collect();
    numbers.resize(dice * 8, 0.0);
    numbers
}

fn packed(numbers: impl Iterator<Item = f32>) -> String {
    let bytes: Vec<u8> = numbers.flat_map(f32::to_le_bytes).collect();
    BASE64_STANDARD.encode(bytes)
}

fn look_name(kind: Kind, show: DiceShow) -> String {
    match show {
        DiceShow::Table => kind.name(),
        DiceShow::Stage => format!("paper {}", kind.name()),
    }
}

/// The triangles and numbers of a die, for the page.
fn look(kind: Kind, show: DiceShow) -> Arc<str> {
    let name = look_name(kind, show);
    if let Some(known) = known_look(&name) {
        return known;
    }
    let shape = Shape::get(kind);
    let triangles = match show {
        DiceShow::Table => shape.triangles(),
        DiceShow::Stage => shape.triangles_with(LINE),
    };
    let vertices = triangles
        .positions
        .iter()
        .zip(&triangles.normals)
        .zip(&triangles.uvs)
        .flat_map(|((position, normal), uv)| [&position[..], normal, uv].concat());
    let mut look = match show {
        DiceShow::Table => {
            let (width, height) = shape.texture_size();
            let numbers = shape.numbers_mask();
            let numbers: Vec<u8> = numbers.iter().map(|c| (c * 255.0).round() as u8).collect();
            json!({
                "width": width,
                "height": height,
                "numbers": BASE64_STANDARD.encode(numbers),
            })
        }
        DiceShow::Stage => written(&shape),
    };
    look["name"] = json!(name);
    look["vertices"] = json!(packed(vertices));
    let look: Arc<str> = look.to_string().into();
    looks().insert(name, look.clone());
    look
}

/// What the page writes on a die of paper, in the font of the theme.
fn written(shape: &Shape) -> Value {
    let labels = shape.labels();
    let several = labels.iter().filter(|label| label.tile == 0).count() > 1;
    // A single number fills its tile, so that it stays sharp. The page then shows
    // it as large as it should be.
    let writing = if shape.sides() == 10 {
        WRITING_D10
    } else {
        WRITING
    };
    let zoom = match labels.first() {
        Some(label) if !several => writing.map(|size| WRITTEN / (size * label.size)),
        _ => [1.0; 2],
    };
    let labels: Vec<Value> = labels
        .iter()
        .map(|label| {
            json!({
                "tile": label.tile,
                "text": label.text,
                "center": label.center,
                "angle": label.angle,
                "size": if several { label.size } else { WRITTEN },
            })
        })
        .collect();
    json!({ "labels": labels, "tiles": shape.tiles(), "zoom": zoom })
}

/// The look with this name, once a die that has it was rolled.
pub fn known_look(name: &str) -> Option<Arc<str>> {
    looks().get(name).cloned()
}

fn looks() -> std::sync::MutexGuard<'static, HashMap<String, Arc<str>>> {
    static LOOKS: OnceLock<Mutex<HashMap<String, Arc<str>>>> = OnceLock::new();
    LOOKS
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use adventure_sheet_core::sheet::dice::RollKind;

    #[test]
    fn the_page_gets_every_die_in_every_step() {
        for (show, prefix) in [(DiceShow::Table, ""), (DiceShow::Stage, "paper ")] {
            let request = RollRequest::new("Roll", RollKind::Custom("2d20kh1+d100+3".into()));
            let dice = Dice::roll(request, (412.0, 660.0), show, 4);
            let throw: Value = serde_json::from_str(&dice.throw).unwrap();
            assert_eq!(throw["serial"], 4);
            let looks = throw["dice"].as_array().unwrap().iter();
            let looks: Vec<_> = looks.map(|die| die["look"].as_str().unwrap()).collect();
            let expected = ["20", "20", "tens", "ones"].map(|name| format!("{prefix}{name}"));
            assert_eq!(looks, expected);
            for name in looks {
                let look: Value = serde_json::from_str(&known_look(name).unwrap()).unwrap();
                assert_eq!(look["name"], name);
                let part = match show {
                    DiceShow::Table => "numbers",
                    DiceShow::Stage => "labels",
                };
                assert!(!look[part].is_null(), "{name}");
            }
            let frames = BASE64_STANDARD.decode(throw["frames"].as_str().unwrap());
            assert_eq!(frames.unwrap().len() % (4 * 8 * 4), 0);
            assert_eq!(dice.sum.last(), Some(&Part::Total(dice.total.to_string())));
            assert_eq!(dice.summary(), format!("Roll: {}.", dice.total));
        }
    }
}
