//! A roll of the 3D dice, ready to be played back by `assets/dice.js`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use adventure_sheet_core::sheet::dice::RollRequest;
use adventure_sheet_dice::shape::{Kind, Shape};
use adventure_sheet_dice::table::{STEP, Spot, Surface, Throw};
use adventure_sheet_dice::{self as dice, Part, Rolled};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use glam::Vec2;
use serde_json::json;
use uuid::Uuid;

/// Width in pixels of the soft edge around the numbers. `assets/dice.js` knows it.
const EDGE: f32 = 16.0;
/// Bright enough for dark numbers, such as the orange die.
const BRIGHT: f32 = 0.5;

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
    /// Roll over a table of this size in pixels. `largest` is how much larger than
    /// normal a few dice may be.
    pub fn roll(request: RollRequest, size: (f32, f32), largest: f32, serial: u64) -> Self {
        let seed = Uuid::new_v4().as_u64_pair().0;
        let Rolled { tray, thrown } = Rolled::new(request.expr(), seed);
        let surface = Surface {
            size: Vec2::new(size.0.max(100.0), size.1.max(100.0)),
            panel: (Vec2::ZERO, Vec2::ZERO),
            largest,
        };
        let throw = Throw::new(&tray.dice, thrown, surface, seed);
        let looks: Vec<_> = dice::pieces(&tray.dice)
            .map(|piece| {
                let (kind, die) = (piece.kind, &tray.dice[piece.die]);
                // Drawn now, so that the page does not wait for it later.
                look(kind);
                let color = dice::color(die, false);
                json!({
                    "look": kind.name(),
                    "color": color.to_array(),
                    "ink": if color.dot(glam::Vec3::new(0.3, 0.59, 0.11)) > BRIGHT { 0.04 } else { 1.0 },
                    "rest": dice::color(die, true).to_array(),
                    "kept": die.kept,
                })
            })
            .collect();
        let frames = throw.frames().flat_map(|spots| frame(&spots, looks.len()));
        let throw = json!({
            "serial": serial,
            "step": STEP,
            "size": surface.size.to_array(),
            "dice": looks,
            "frames": packed(frames),
        });
        Self {
            serial,
            total: tray.total(),
            sum: dice::sum(&tray),
            natural: request.is_d20().then(|| dice::natural(&tray)).flatten(),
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

/// The triangles and numbers of a die, for the page.
fn look(kind: Kind) -> Arc<str> {
    let name = kind.name();
    if let Some(known) = known_look(&name) {
        return known;
    }
    let shape = Shape::get(kind);
    let triangles = shape.triangles();
    let vertices = triangles
        .positions
        .iter()
        .zip(&triangles.normals)
        .zip(&triangles.uvs)
        .flat_map(|((position, normal), uv)| [&position[..], normal, uv].concat());
    let (width, height) = shape.texture_size();
    let numbers: Vec<u8> = shape
        .numbers_edge(EDGE)
        .iter()
        .map(|cover| (cover * 255.0).round() as u8)
        .collect();
    let look: Arc<str> = json!({
        "name": name,
        "vertices": packed(vertices),
        "width": width,
        "height": height,
        "numbers": BASE64_STANDARD.encode(numbers),
    })
    .to_string()
    .into();
    looks().insert(name, look.clone());
    look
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
        let request = RollRequest::new("Roll", RollKind::Custom("2d20kh1+d100+3".into()));
        let dice = Dice::roll(request, (412.0, 660.0), 2.0, 4);
        let throw: serde_json::Value = serde_json::from_str(&dice.throw).unwrap();
        assert_eq!(throw["serial"], 4);
        let looks: Vec<_> = throw["dice"].as_array().unwrap().iter().collect();
        assert_eq!(looks.len(), 4);
        assert_eq!(looks[0]["look"], "20");
        assert_eq!(looks[2]["look"], "tens");
        assert_eq!(looks[3]["look"], "ones");
        assert!(
            looks
                .iter()
                .all(|die| known_look(die["look"].as_str().unwrap()).is_some())
        );
        let frames = BASE64_STANDARD.decode(throw["frames"].as_str().unwrap());
        assert_eq!(frames.unwrap().len() % (4 * 8 * 4), 0);
        assert_eq!(dice.sum.last(), Some(&Part::Total(dice.total.to_string())));
        assert_eq!(dice.summary(), format!("Roll: {}.", dice.total));
    }
}
