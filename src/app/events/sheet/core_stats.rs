use crate::app::App;
use crate::models::{UpdateCharacterRequest, app_state::PickerMode};
use crossterm::event::{KeyCode, KeyEvent};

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
            if let Some(ref mut ch) = app.active_character {
                let new_val = !ch.inspiration;
                let character = ch.clone();
                let req = UpdateCharacterRequest {
                    inspiration: Some(new_val),
                    ..UpdateCharacterRequest::from_character(&character)
                };
                let rt = app.rt.clone();
                let id = character.id;
                if let Ok(updated) = rt.block_on(app.client.update_character(id, &req)) {
                    app.active_character = Some(updated);
                    app.status_msg = if new_val {
                        "Inspiration gained!".into()
                    } else {
                        "Inspiration spent.".into()
                    };
                }
            }
        }
        // Death save success: 's'
        KeyCode::Char('s') => {
            if app.death_saves_success < 3 {
                app.death_saves_success += 1;
            } else {
                app.death_saves_success = 0;
            }
            persist_death_saves(app);
            app.status_msg = format!("Death successes: {}", app.death_saves_success);
        }
        // Death save fail: 'd'
        KeyCode::Char('d') | KeyCode::Char('D') => {
            if app.death_saves_fail < 3 {
                app.death_saves_fail += 1;
            } else {
                app.death_saves_fail = 0;
            }
            persist_death_saves(app);
            app.status_msg = format!("Death fails: {}", app.death_saves_fail);
        }
        // Spend one of the selected hit dice; past the last one, all are back
        KeyCode::Char('h') => {
            let dice = app.hit_dice();
            let Some(&(size, total, used)) = dice.get(app.hit_die_selected).or(dice.first()) else {
                return;
            };
            let Some(idx) = crate::app::hit_die_index(size) else {
                return;
            };
            let used = if used < total { used + 1 } else { 0 };
            app.hit_dice_used[idx] = used as u8;
            app.status_msg = format!("Hit dice left: {}/{total} d{size}", total - used);
            persist_hit_dice(app, size, used);
        }
        // Next hit die type of a multiclass character
        KeyCode::Char('H') => {
            let dice = app.hit_dice();
            app.hit_die_selected = (app.hit_die_selected + 1) % dice.len().max(1);
            if let Some((size, ..)) = dice.get(app.hit_die_selected) {
                app.status_msg = format!("h now spends d{size}");
            }
        }
        // Short rest: Ctrl+S
        KeyCode::Char('S') => {
            do_short_rest(app);
        }
        // Long rest: Ctrl+L
        KeyCode::Char('L') => {
            do_long_rest(app);
        }
        // Condition picker
        KeyCode::Char('c') => {
            app.picker_mode = PickerMode::ConditionPicker;
            app.picker_selected = 0;
        }
        _ => {}
    }

    pub fn persist_death_saves(app: &mut App) {
        let id = match app.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = app.rt.clone();
        let s = app.death_saves_success as i32;
        let f = app.death_saves_fail as i32;
        if let Ok(updated) = rt.block_on(app.client.patch_death_saves(id, s, f)) {
            app.active_character = Some(updated);
        }
    }

    fn persist_hit_dice(app: &mut App, size: i32, expended: i32) {
        let id = match app.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = app.rt.clone();
        if let Err(e) = rt.block_on(app.client.patch_hit_dice(id, size, expended)) {
            app.status_msg = format!("Hit dice not saved: {e}");
        }
    }

    pub fn do_long_rest(app: &mut App) {
        let id = match app.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = app.rt.clone();
        match rt.block_on(app.client.long_rest(id)) {
            Ok(updated) => {
                app.death_saves_success = 0;
                app.death_saves_fail = 0;
                app.spell_slots_used = [0u8; 9];
                app.hit_dice_used = [0u8; 4];
                app.active_character = Some(updated);
                app.refill_local_uses(true);
                app.status_msg = "Long rest complete! HP and spell slots restored.".to_string();
            }
            Err(e) => app.status_msg = format!("Long rest failed: {e}"),
        }
    }

    pub fn do_short_rest(app: &mut App) {
        let id = match app.active_character.as_ref().map(|c| c.id) {
            Some(id) => id,
            None => return,
        };
        let rt = app.rt.clone();
        match rt.block_on(app.client.short_rest(id)) {
            Ok(updated) => {
                app.active_character = Some(updated);
                app.refill_local_uses(false);
                app.status_msg = "Short rest complete! Short-rest resources restored.".to_string();
            }
            Err(e) => app.status_msg = format!("Short rest failed: {e}"),
        }
    }
}
