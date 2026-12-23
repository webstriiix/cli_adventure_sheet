//! The 3D dice, without anything that draws them: what they look like, how they
//! roll over a screen, and what the roll adds up to.
//!
//! The values and the physics of a single tray come from `tinhorn-core`. The
//! values are drawn before the dice move, so the animation never changes a result.

use glam::Vec3;
pub use tinhorn_core::app::{App as Tray, Die};

mod numerals;
pub mod shape;
pub mod table;

/// Dice listed one by one in the result; more than this only shows the sum.
const MAX_LISTED: usize = 12;
/// Longest roll in simulation steps. The simulation stops every die after 8
/// seconds; exploding dice can follow one another.
const MAX_STEPS: usize = 40_000;

/// The die that Advantage or Disadvantage leaves out.
const DROPPED: Vec3 = Vec3::splat(0.22);

const COLORS: [Vec3; 6] = [
    Vec3::new(0.80, 0.16, 0.20),
    Vec3::new(0.20, 0.42, 0.88),
    Vec3::new(0.55, 0.27, 0.80),
    Vec3::new(0.88, 0.50, 0.12),
    Vec3::new(0.10, 0.58, 0.62),
    Vec3::new(0.78, 0.25, 0.55),
];

/// The color of a die in sRGB, 0 to 1.
pub fn color(die: &Die, finished: bool) -> Vec3 {
    if finished && !die.kept {
        DROPPED
    } else {
        COLORS[die.color_idx % COLORS.len()]
    }
}

/// Whether an expression such as "2d6+3" can be rolled.
pub fn can_roll(expr: &str) -> bool {
    tinhorn_core::parse::parse(expr).is_ok()
}

/// Move on until all dice lie still.
pub fn settle(tray: &mut Tray) {
    for _ in 0..MAX_STEPS {
        if tray.all_settled() {
            break;
        }
        tray.update(tinhorn_core::physics::STEP);
    }
}

/// The values of a roll.
pub struct Rolled {
    pub tray: Tray,
    /// Dice thrown at once. The ones after them came from exploding dice.
    pub thrown: usize,
}

impl Rolled {
    pub fn new(expr: String, seed: u64) -> Self {
        let mut tray = Tray::with_seed(expr, seed);
        let thrown = tray.dice.len();
        settle(&mut tray);
        tray.take_sounds();
        tray.particles.clear();
        Self { tray, thrown }
    }
}

/// The value of the first die that counts, which is the d20 of a d20 roll.
pub fn natural(tray: &Tray) -> Option<u32> {
    tray.dice.iter().find(|d| d.kept).map(|d| d.final_value)
}

/// A part of the sum of a roll.
#[derive(Debug, Clone, PartialEq)]
pub enum Part {
    Plain(String),
    /// A die that does not count, in brackets.
    Dropped(String),
    Total(String),
}

impl Part {
    pub fn text(&self) -> &str {
        match self {
            Self::Plain(text) | Self::Dropped(text) | Self::Total(text) => text,
        }
    }
}

/// The whole sum, "17 + 3 = 20".
pub fn sum(tray: &Tray) -> Vec<Part> {
    let modifier = tray.modifier;
    let total = Part::Total(tray.total().to_string());
    // A single die without a modifier is its own total.
    if tray.dice.len() == 1 && modifier == 0 {
        return vec![total];
    }
    let mut parts = Vec::new();
    if tray.dice.len() > MAX_LISTED {
        parts.push(Part::Plain((tray.total() - modifier).to_string()));
    } else {
        let (kept, dropped): (Vec<_>, Vec<_>) = tray.dice.iter().partition(|d| d.kept);
        let values: Vec<String> = kept
            .iter()
            .map(|d| match d.mult {
                1 => d.final_value.to_string(),
                times => format!("{}×{times}", d.final_value),
            })
            .collect();
        parts.push(Part::Plain(values.join(" + ")));
        for die in dropped {
            parts.push(Part::Dropped(format!(" ({})", die.final_value)));
        }
    }
    match modifier {
        0 => {}
        1.. => parts.push(Part::Plain(format!(" + {modifier}"))),
        _ => parts.push(Part::Plain(format!(" - {}", -modifier))),
    }
    parts.push(Part::Plain(" = ".into()));
    parts.push(total);
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sum_shows_every_die() {
        let text = |expr: &str| {
            let rolled = Rolled::new(expr.into(), 7);
            let text: String = sum(&rolled.tray).iter().map(Part::text).collect();
            (text, rolled.tray)
        };
        let (shown, tray) = text("1d20+3");
        let value = natural(&tray).unwrap() as i32;
        assert_eq!(shown, format!("{value} + 3 = {}", value + 3));

        let (shown, tray) = text("2d20kh1-1");
        let dropped = tray.dice.iter().find(|d| !d.kept).unwrap().final_value;
        let value = natural(&tray).unwrap() as i32;
        assert_eq!(shown, format!("{value} ({dropped}) - 1 = {}", value - 1));

        let (shown, tray) = text("d6");
        assert_eq!(shown, tray.total().to_string());

        let (shown, tray) = text("20d6+5");
        assert_eq!(
            shown,
            format!("{} + 5 = {}", tray.total() - 5, tray.total())
        );
    }
}
