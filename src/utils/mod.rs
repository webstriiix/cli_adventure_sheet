pub mod logs;
pub mod proficiency;
pub mod server;
pub mod spell_info;
pub mod storage;
pub mod text;
pub mod weapon_mastery;
pub mod weapon_properties;
use ratatui::layout::{Constraint, Layout, Rect};

pub use text::{clean_5etools_markup, clean_entry_to_lines};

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
