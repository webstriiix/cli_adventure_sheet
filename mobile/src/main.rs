//! Adventure Sheets on Android. The rules, the data and the server access are
//! in `adventure_sheet_core`, shared with the terminal app.

mod dice;
mod downloads;
mod folder;
mod screens;
mod theme;
mod view;
mod worker;

fn main() {
    dioxus::launch(screens::App);
}
