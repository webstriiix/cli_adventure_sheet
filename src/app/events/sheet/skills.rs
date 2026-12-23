use crate::app::App;
use crate::models::rules::SKILLS;
use crossterm::event::{KeyCode, KeyEvent};

pub fn handle_skills_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc | KeyCode::Left => app.sidebar_focused = true,
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Up | KeyCode::Char('k') => {
            if app.selected_list_index > 0 {
                app.selected_list_index -= 1;
            } else {
                app.selected_list_index = SKILLS.len() - 1;
            }
            let idx = app.selected_list_index;
            app.sheet_table_state.select(Some(idx));
        }
        KeyCode::Down | KeyCode::Char('j') => {
            app.selected_list_index = (app.selected_list_index + 1) % SKILLS.len();
            let idx = app.selected_list_index;
            app.sheet_table_state.select(Some(idx));
        }
        KeyCode::Enter | KeyCode::Char(' ') => {
            let skill_name = SKILLS[app.selected_list_index].0.to_lowercase();
            app.toggle_proficiency("skill", &skill_name);
        }
        _ => {}
    }
}
