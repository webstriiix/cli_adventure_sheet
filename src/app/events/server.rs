use crate::app::App;
use crate::widgets::text_input::handle_text_input_key;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn handle_server_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Enter => app.connect_to_typed_server(),
        KeyCode::Esc => match app.server_back.take() {
            Some(screen) => {
                app.core.forget_not_found();
                app.screen = screen;
            }
            None => app.should_quit = true,
        },
        KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            app.server_input.clear();
        }
        _ => {
            handle_text_input_key(&mut app.server_input, key);
        }
    }
}
