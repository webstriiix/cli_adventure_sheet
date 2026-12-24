//! The table of a virtual tabletop: a map, who stands on it, and whose turn it is.
//! Nothing here draws anything.
//!
//! A [`Host`] holds the [`Battle`] and the dice. It turns a [`Command`] into a list
//! of [`Event`]s, or refuses it. The events hold every roll, so another copy of the
//! battle that takes in the same events stays equal to the one of the host. That is
//! how players on other devices will follow the game: they send commands to the host
//! and get events back.

mod battle;
mod foes;
mod host;
mod map;
mod unit;

pub use battle::{Battle, Event, Phase, Turn};
pub use foes::plan;
pub use host::{Command, Host, Refusal, Target};
pub use map::{Block, Map, MapError, Sight, Square, Steps, Thing};
pub use unit::{Ability, Dice, Kind, Save, Sheet, Side, Unit, UnitId};

#[cfg(test)]
mod tests;
