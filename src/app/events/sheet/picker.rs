use crate::app::App;
use crate::app::ui_state::PickerMode;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use adventure_sheet_core::sheet::combat::ALL_CONDITIONS;

pub fn handle_picker_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            app.picker_mode = PickerMode::None;
            app.asi_feat_mode = false;
            app.inventory_item_detail_modal = None;
            app.status_msg.clear();
        }
        KeyCode::Enter => match app.picker_mode {
            PickerMode::ItemPicker => app.add_item_from_picker(),
            PickerMode::SpellPicker => app.add_spell_from_picker(),
            PickerMode::FeatPicker => {
                if app.asi_feat_mode {
                    app.confirm_feat_asi_choice();
                    app.asi_feat_mode = false;
                }
            }
            PickerMode::AsiFeatChoice => app.confirm_asi_choice(),
            PickerMode::SubclassPicker => app.confirm_subclass_pick(),
            PickerMode::ConditionPicker => {
                if let Some(&cond) = ALL_CONDITIONS.get(app.picker_selected) {
                    app.toggle_condition(cond);
                }
            }
            PickerMode::WeaponMasteryPicker => {
                let weapons = app.filtered_mastery_weapons();
                if let Some(weapon) = weapons.get(app.picker_selected) {
                    let name = weapon.name.clone();
                    app.toggle_weapon_mastery(name);
                }
            }
            PickerMode::None => {}
        },
        // ASI-specific keys
        KeyCode::Tab if app.picker_mode == PickerMode::AsiFeatChoice => {
            // Cycle ability A forward
            app.asi_ability_a = (app.asi_ability_a + 1) % 6;
        }
        KeyCode::BackTab if app.picker_mode == PickerMode::AsiFeatChoice => {
            // Cycle ability B backward
            app.asi_ability_b = if app.asi_ability_b == 0 {
                5
            } else {
                app.asi_ability_b - 1
            };
        }
        KeyCode::Up if app.picker_mode == PickerMode::AsiFeatChoice => {
            app.asi_ability_a = if app.asi_ability_a == 0 {
                5
            } else {
                app.asi_ability_a - 1
            };
        }
        KeyCode::Down if app.picker_mode == PickerMode::AsiFeatChoice => {
            app.asi_ability_a = (app.asi_ability_a + 1) % 6;
        }
        KeyCode::Up => {
            if app.picker_selected > 0 {
                app.picker_selected -= 1;
            }
        }
        KeyCode::Down => {
            let max = match app.picker_mode {
                PickerMode::ItemPicker => app.filtered_items().len(),
                PickerMode::SpellPicker => app.filtered_spells().len(),
                PickerMode::FeatPicker => app.filtered_feats(None).len(),
                PickerMode::ConditionPicker => ALL_CONDITIONS.len(),
                PickerMode::SubclassPicker => app
                    .class_detail
                    .as_ref()
                    .map(|d| d.subclasses.len())
                    .unwrap_or(0),
                PickerMode::WeaponMasteryPicker => app.filtered_mastery_weapons().len(),
                _ => 0,
            };
            if max > 0 && app.picker_selected + 1 < max {
                app.picker_selected += 1;
            }
        }
        KeyCode::Backspace => {
            if app.picker_mode != PickerMode::AsiFeatChoice {
                app.picker_search.pop();
                app.picker_selected = 0;
            }
        }
        KeyCode::Char('f' | 'F') if app.picker_mode == PickerMode::AsiFeatChoice => {
            // Switch to feat picker (in ASI context — uses available-feats endpoint)
            app.asi_feat_mode = true;
            app.picker_mode = PickerMode::FeatPicker;
            app.picker_search.clear();
            app.picker_selected = 0;
            // Pre-fetch available feats from API and store in all_feats for filtering
            if let Some(char_id) = app.active_character.as_ref().map(|c| c.id) {
                let rt = app.rt.clone();
                if let Ok(feats) = rt.block_on(app.client.get_available_feats(char_id)) {
                    app.all_feats = feats;
                }
            }
        }
        // The level of Exhaustion, on its own row only.
        KeyCode::Char(sign @ ('+' | '=' | '-' | '_'))
            if app.picker_mode == PickerMode::ConditionPicker =>
        {
            if ALL_CONDITIONS.get(app.picker_selected) == Some(&"Exhaustion") {
                let delta = if matches!(sign, '+' | '=') { 1 } else { -1 };
                app.change_exhaustion(delta);
            }
        }
        KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::CONTROL) => {
            if app.picker_mode == PickerMode::ItemPicker {
                // Ctrl+K toggles item detail in picker (existing behavior)
            }
        }
        KeyCode::Char(c) if app.picker_mode != PickerMode::AsiFeatChoice => {
            app.picker_search.push(c);
            app.picker_selected = 0;
        }
        _ => {}
    }
}
