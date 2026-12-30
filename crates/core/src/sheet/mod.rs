//! The character sheet: what it shows, and what changes on it.

pub mod actions_view;
pub mod character;
pub mod character_pdf;
pub mod characteristics;
pub mod class_passives;
#[cfg(test)]
mod class_passives_tests;
pub mod combat;
pub mod condition_text;
pub mod creature_size;
pub mod details;
pub mod dice;
pub mod edit;
pub mod feats;
pub mod inventory;
pub mod levelup;
pub mod multiclass;
pub mod speed;
pub mod spells;
pub mod table_file;
pub mod temp_hp;
#[cfg(any(test, feature = "test-support"))]
pub mod test_sheets;
pub mod training;
pub mod weapon_training;
