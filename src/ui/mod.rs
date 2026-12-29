use ratatui::layout::{Constraint, Layout, Rect};

pub mod builder;
pub mod char_list;
pub mod dice_arena;
pub mod dice_image;
pub mod dice_screen;
pub mod edit_character;
pub mod fx;
pub mod login;
pub mod server;
pub mod sheet;
pub mod shortcuts;
pub mod wake;

#[cfg(test)]
mod char_level_tests;
#[cfg(test)]
mod sheet_tabs_tests;

/// A rectangle in the middle of `r`, with this much of its width and height.
pub fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::vertical([
        Constraint::Percentage((100 - percent_y) / 2),
        Constraint::Percentage(percent_y),
        Constraint::Percentage((100 - percent_y) / 2),
    ])
    .split(r);

    Layout::horizontal([
        Constraint::Percentage((100 - percent_x) / 2),
        Constraint::Percentage(percent_x),
        Constraint::Percentage((100 - percent_x) / 2),
    ])
    .split(popup_layout[1])[1]
}
