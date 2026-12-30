mod actions;
pub mod common;
mod core_stats;
mod dice;
mod export;
mod features;
mod hp;
mod inventory;
mod notes;
mod picker;
mod skills;
mod spells;

use crate::app::App;
use crate::app::dice::D20Mode;
use crate::app::ui_state::{PickerMode, Screen, SheetTab};
use crossterm::event::{KeyCode, KeyEvent};

pub use actions::{handle_actions_key, select_sub_tab};
pub use common::handle_default_content_key;
pub use core_stats::{handle_core_stats_key, open_speed_detail};
pub use dice::{handle_dice_key, handle_roll_menu_key, handle_slot_menu_key};
pub use features::handle_features_key;
pub use hp::handle_hp_key;
pub use inventory::handle_inventory_key;
pub use notes::{handle_notes_edit_key, handle_notes_key};
pub use picker::handle_picker_key;
pub use skills::handle_skills_key;
pub use spells::handle_spells_key;

pub fn handle_sheet_key(app: &mut App, key: KeyEvent) {
    // Handle notes editing mode
    if app.editing_notes {
        handle_notes_edit_key(app, key);
        return;
    }

    // Handle picker mode (item/spell/feat/subclass/ASI)
    if app.picker_mode != PickerMode::None {
        handle_picker_key(app, key);
        return;
    }

    // Drain any queued level-up prompts (subclass / ASI choice)
    if !app.level_up_queue.is_empty() {
        app.drain_level_up_queue();
        return; // Let the overlay render first before processing other keys
    }

    if app.hp_prompt.is_some() {
        handle_hp_key(app, key);
        return;
    }
    if app.export_menu.is_some() {
        export::handle_key(app, key);
        return;
    }
    if app.dice.is_some() {
        handle_dice_key(app, key);
        return;
    }
    // The details of a speed or a condition, over the Core Stats tab
    if app.core_stats_detail_modal.is_some() {
        core_stats::handle_core_stats_detail_key(app, key);
        return;
    }
    if app.roll_menu.is_some() {
        handle_roll_menu_key(app, key);
        return;
    }
    if app.slot_menu.is_some() {
        handle_slot_menu_key(app, key);
        return;
    }
    if handle_roll_key(app, key) {
        return;
    }
    if handle_global_key(app, key) {
        return;
    }
    if !only_reads(app, key) && app.refuse_while_sheet_refreshes() {
        return;
    }

    // CoreStats global keys — work regardless of sidebar focus
    if app.sheet_tab == SheetTab::CoreStats {
        match key.code {
            KeyCode::Char('i')
            | KeyCode::Char('s')
            | KeyCode::Char('S')
            | KeyCode::Char('d')
            | KeyCode::Char('D')
            | KeyCode::Char('c') => {
                handle_core_stats_key(app, key);
                return;
            }
            _ => {}
        }
    }

    if app.sidebar_focused {
        match key.code {
            KeyCode::Esc => {
                app.save_open_sheet();
                app.status_msg.clear();
                app.refresh_characters();
                app.screen = Screen::CharacterList;
            }
            KeyCode::Char('q') => app.should_quit = true,
            KeyCode::Char('e') => {
                if let Some(character_id) = app.active_character.as_ref().map(|c| c.id) {
                    app.open_builder_edit(character_id, true);
                }
            }
            KeyCode::Char('E') => {
                if let Some(character) = app.active_character.clone() {
                    app.open_edit_character(&character, true);
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if app.sheet_tab_index > 0 {
                    app.open_sheet_tab(app.sheet_tab_index - 1);
                }
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if app.sheet_tab_index + 1 < SheetTab::ALL.len() {
                    app.open_sheet_tab(app.sheet_tab_index + 1);
                }
            }
            KeyCode::Enter | KeyCode::Right => {
                app.sidebar_focused = false;
                app.selected_list_index = 0;
            }
            _ => {}
        }
    } else {
        // Content panel focused — dispatch per tab
        match app.sheet_tab {
            SheetTab::Notes => handle_notes_key(app, key),
            SheetTab::Inventory => handle_inventory_key(app, key),
            SheetTab::Spells => handle_spells_key(app, key),
            SheetTab::Features => handle_features_key(app, key),
            SheetTab::CoreStats => handle_core_stats_key(app, key),
            SheetTab::Actions => handle_actions_key(app, key),
            SheetTab::Skills => handle_skills_key(app, key),
            _ => handle_default_content_key(app, key),
        }
    }
}

/// Keys that change nothing on the server, so they also work while the sheet
/// is a saved copy. A new key counts as a change until it is listed here.
fn only_reads(app: &App, key: KeyEvent) -> bool {
    let in_popup = app.actions_detail_modal.is_some()
        || app.spell_detail_modal.is_some()
        || app.core_stats_detail_modal.is_some()
        || app.inventory_item_detail_modal.is_some();
    match key.code {
        _ if in_popup => true,
        // A use that is only counted on this computer
        KeyCode::Char('-' | '_' | '+' | '=') if app.sheet_tab == SheetTab::Actions => {
            !app.sidebar_focused && actions::counts_here(app)
        }
        KeyCode::Enter => app.sidebar_focused,
        // Opens the condition list. Choosing one is a change: toggle_condition
        // refuses it while the server's data is not confirmed.
        KeyCode::Char('c') => true,
        // Quit, move, details, concentration
        KeyCode::Char(c) => "qjkKz".contains(c),
        KeyCode::Backspace | KeyCode::Delete => false,
        _ => true,
    }
}

/// `-` and `+` change the HP where they have no other use, and `m` switches the
/// animations off and on. `x` asks what to save the character as.
fn handle_global_key(app: &mut App, key: KeyEvent) -> bool {
    let in_popup = app.actions_detail_modal.is_some()
        || app.spell_detail_modal.is_some()
        || app.core_stats_detail_modal.is_some()
        || app.inventory_item_detail_modal.is_some();
    if in_popup {
        return false;
    }
    let free = app.sidebar_focused || app.sheet_tab == SheetTab::CoreStats;
    match key.code {
        KeyCode::Char('-') if free => app.open_hp_prompt(false),
        KeyCode::Char('+' | '=') if free => app.open_hp_prompt(true),
        KeyCode::Char('m') => app.status_msg = app.fx.switch(),
        KeyCode::Char('x') => export::open(app),
        _ => return false,
    }
    true
}

/// `r` rolls what is selected and `R` opens the list of rolls, on every tab.
/// Features & Traits already uses both for its own counters. On Skills, Actions
/// and Spells, `A`, `S` and `N` roll the selected row with advantage,
/// disadvantage or neither.
fn handle_roll_key(app: &mut App, key: KeyEvent) -> bool {
    let in_popup = app.actions_detail_modal.is_some()
        || app.spell_detail_modal.is_some()
        || app.core_stats_detail_modal.is_some()
        || app.inventory_item_detail_modal.is_some()
        || app.editing_proficiencies;
    let taken = app.sheet_tab == SheetTab::Features && !app.sidebar_focused;
    if in_popup || taken || app.active_character.is_none() {
        return false;
    }
    // Core Stats keeps S for the short rest.
    let mode_keys = !app.sidebar_focused
        && matches!(
            app.sheet_tab,
            SheetTab::Skills | SheetTab::Actions | SheetTab::Spells
        );
    match key.code {
        KeyCode::Char('r') if !app.sidebar_focused => app.roll_selected(None),
        KeyCode::Char('A') if mode_keys => app.roll_selected(Some(D20Mode::Advantage)),
        KeyCode::Char('S') if mode_keys => app.roll_selected(Some(D20Mode::Disadvantage)),
        KeyCode::Char('N') if mode_keys => app.roll_selected(Some(D20Mode::Normal)),
        KeyCode::Char('r' | 'R') => app.open_roll_menu(),
        _ => return false,
    }
    true
}
