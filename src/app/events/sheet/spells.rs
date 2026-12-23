use crate::app::App;
use crate::app::ui_state::PickerMode;
use adventure_sheet_core::sheet::details::spell_description;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn handle_spells_key(app: &mut App, key: KeyEvent) {
    // If spell detail modal is open, Up/Down scrolls, any other key closes it
    if app.spell_detail_modal.is_some() {
        match key.code {
            KeyCode::Up => {
                if app.content_scroll > 0 {
                    app.content_scroll -= 1;
                }
            }
            KeyCode::Down => {
                app.content_scroll += 1;
            }
            _ => {
                app.spell_detail_modal = None;
            }
        }
        return;
    }

    // Check for Shift+K first so it isn't swallowed by other handlers
    if key.code == KeyCode::Char('K')
        || (key.code == KeyCode::Char('k') && key.modifiers.contains(KeyModifiers::SHIFT))
    {
        open_spell_detail_modal(app);
        return;
    }

    match key.code {
        // Level tab navigation
        KeyCode::Tab => {
            let max_level = app
                .char_spells
                .iter()
                .filter_map(|cs| {
                    app.all_spells
                        .iter()
                        .find(|s| s.id == cs.spell_id)
                        .map(|s| s.level)
                })
                .max()
                .unwrap_or(0);
            let max_tab = std::cmp::min((max_level + 1) as usize + 1, 11);
            if app.spell_level_tab_index + 1 < max_tab {
                app.spell_level_tab_index += 1;
            }
            app.spell_level_filter = match app.spell_level_tab_index {
                0 => None,
                n => Some(n as i32 - 1),
            };
            app.selected_list_index = 0;
            return;
        }
        KeyCode::BackTab => {
            if app.spell_level_tab_index > 0 {
                app.spell_level_tab_index -= 1;
            }
            app.spell_level_filter = match app.spell_level_tab_index {
                0 => None,
                n => Some(n as i32 - 1),
            };
            app.selected_list_index = 0;
            return;
        }
        KeyCode::Esc | KeyCode::Left => app.sidebar_focused = true,
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Char('a') => {
            app.picker_mode = PickerMode::SpellPicker;
            app.picker_search.clear();
            app.picker_selected = 0;
            app.status_msg.clear();
        }
        KeyCode::Char('d') => {
            app.remove_selected_spell();
        }
        KeyCode::Char('p') => {
            app.toggle_spell_prepared();
        }
        // Expending spell slots: 1-9
        KeyCode::Char(c) if c.is_ascii_digit() && c != '0' => {
            if let Some(slot_idx) = c.to_digit(10).map(|d| d as usize - 1) {
                app.spend_spell_slot(slot_idx);
            }
        }
        // Recovering spell slots: shift+1-9 using characters
        KeyCode::Char(c) if "!@#$%^&*()".contains(c) => {
            let shift_chars = ")!@#$%^&*(";
            if let Some(num) = shift_chars.find(c)
                && num > 0
                && num <= 9
            {
                let slot_idx = num - 1;
                app.recover_spell_slot(slot_idx);
            }
        }
        // Concentrate on selected spell (z to toggle)
        KeyCode::Char('z') => {
            let filtered = app.char_spells_filtered();
            let spell_id = filtered.get(app.selected_list_index).map(|s| s.spell_id);
            if let Some(sid) = spell_id {
                app.toggle_concentration(sid);
            }
        }
        KeyCode::Up => {
            if app.selected_list_index > 0 {
                app.selected_list_index -= 1;
            }
        }
        KeyCode::Down => {
            let filtered_count = app.char_spells_filtered().len();
            if filtered_count > 0 && app.selected_list_index + 1 < filtered_count {
                app.selected_list_index += 1;
            }
        }
        _ => {}
    }

    fn open_spell_detail_modal(app: &mut App) {
        let filtered = app.char_spells_filtered();
        if filtered.is_empty() || app.selected_list_index >= filtered.len() {
            return;
        }

        let char_spell = filtered[app.selected_list_index];

        if let Some(spell) = app.all_spells.iter().find(|s| s.id == char_spell.spell_id) {
            let name = app.spell_name(spell.id);

            let desc = spell_description(spell);
            app.content_scroll = 0;
            app.spell_detail_modal = Some((name, desc));
        }
    }
}
