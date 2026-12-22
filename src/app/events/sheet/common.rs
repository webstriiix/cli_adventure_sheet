use crate::app::App;
use crossterm::event::{KeyCode, KeyEvent};

pub fn handle_default_content_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc | KeyCode::Left => app.sidebar_focused = true,
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Up => {
            if app.content_scroll > 0 {
                app.content_scroll -= 1;
            }
        }
        KeyCode::Down => scroll_info_down(app),
        _ => {}
    }
}

/// Scroll an info tab one line down, stopping at its last line.
pub fn scroll_info_down(app: &mut App) {
    app.content_scroll = (app.content_scroll + 1).min(app.content_scroll_max.get());
}
