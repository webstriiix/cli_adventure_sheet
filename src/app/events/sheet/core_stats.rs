use crate::app::App;
use crate::app::ui_state::PickerMode;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The details of the speed: where each part comes from, line by line.
pub fn open_speed_detail(app: &mut App) {
    let title = format!("Speed: {} ft", app.speed());
    app.core_stats_detail_modal = Some((title, app.speed_description()));
    app.content_scroll = 0;
}

/// While the details of the speed or a condition are open, Up/Down scroll them
/// and any other key closes them.
pub fn handle_core_stats_detail_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Up => app.content_scroll = app.content_scroll.saturating_sub(1),
        KeyCode::Down => app.content_scroll += 1,
        _ => app.core_stats_detail_modal = None,
    }
}

pub fn handle_core_stats_key(app: &mut App, key: KeyEvent) {
    if app.editing_proficiencies {
        match key.code {
            KeyCode::Esc | KeyCode::Char('p') => app.editing_proficiencies = false,
            KeyCode::Up => {
                if app.selected_ability_idx > 0 {
                    app.selected_ability_idx -= 1;
                } else {
                    app.selected_ability_idx = 5;
                }
            }
            KeyCode::Down => {
                app.selected_ability_idx = (app.selected_ability_idx + 1) % 6;
            }
            KeyCode::Enter => {
                let name =
                    crate::models::rules::ABILITY_NAMES[app.selected_ability_idx].to_lowercase();
                app.toggle_proficiency("saving_throw", &name);
            }
            _ => {}
        }
        return;
    }

    match key.code {
        KeyCode::Char('K') => open_speed_detail(app),
        KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::SHIFT) => open_speed_detail(app),
        KeyCode::Esc | KeyCode::Left => app.sidebar_focused = true,
        KeyCode::Char('q') => app.should_quit = true,
        // Proficiency toggle mode
        KeyCode::Char('p') => {
            app.editing_proficiencies = true;
            app.selected_ability_idx = 0;
            app.status_msg = "Proficiency Edit Mode: Use arrows to select, Enter to cycle.".into();
        }
        // Inspiration toggle
        KeyCode::Char('i') => {
            app.toggle_inspiration();
        }
        // Death save success: 's'
        KeyCode::Char('s') => {
            app.cycle_death_save_successes();
        }
        // Death save fail: 'd'
        KeyCode::Char('d') | KeyCode::Char('D') => {
            app.cycle_death_save_failures();
        }
        // Spend one of the selected hit dice; past the last one, all are back
        KeyCode::Char('h') => {
            app.cycle_hit_dice_used();
        }
        // Next hit die type of a multiclass character
        KeyCode::Char('H') => {
            app.select_next_hit_die();
        }
        // Short rest: Ctrl+S
        KeyCode::Char('S') => {
            app.short_rest();
            if app.status_msg.starts_with("Short rest complete") {
                app.fx.short_rest();
            }
        }
        // Long rest: Ctrl+L
        KeyCode::Char('L') => {
            app.long_rest();
            if app.status_msg.starts_with("Long rest complete") {
                app.fx.long_rest();
            }
        }
        // Condition picker
        KeyCode::Char('c') => {
            app.picker_mode = PickerMode::ConditionPicker;
            app.picker_selected = 0;
        }
        _ => {}
    }
}
