//! The rules, data and server access of Adventure Sheets, without any screen.
//!
//! An app holds one [`Core`]: the signed-in account, the open character and the
//! character that is being built. It shows what is in there, and calls the
//! methods of `Core` for what the player does. Those talk to the server on the
//! tokio runtime that was handed over, wait for the answer, and leave a message
//! for the player in [`Core::status_msg`].
//!
//! - [`sheet`]: what a character sheet shows and what changes on it, such as
//!   actions, rolls, rests, spells and items.
//! - [`builder`]: the choices of a new character, and saving them.
//! - [`import`]: characters from a JSON file.
//! - [`client`], [`models`]: the server and its data.
//! - [`utils::storage`]: sign-in, settings and the offline copy on this device.
//!   On Android, call [`utils::folders::use_folder`] first.

pub mod builder;
pub mod client;
pub mod import;
pub mod models;
pub mod pdf;
pub mod refresh;
pub mod sheet;
mod state;
#[cfg(any(test, feature = "test-support", feature = "headless"))]
pub mod test_env;
pub mod text_input;
pub mod utils;
mod wake;

pub use refresh::{Refreshed, Showing};
pub use state::{ClassFeatureSection, Core, LevelUpPrompt, hit_die_index};
pub use wake::Wake;
