use crate::app::App;
use crate::app::ui_state::PickerMode;
use adventure_sheet_core::sheet::details::item_description;
use crossterm::event::{KeyCode, KeyEvent};

pub fn handle_inventory_key(app: &mut App, key: KeyEvent) {
    if app.inventory_item_detail_modal.is_some() {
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
                app.inventory_item_detail_modal = None;
            }
        }
        return;
    }
    match key.code {
        KeyCode::Esc | KeyCode::Left => app.sidebar_focused = true,
        KeyCode::Char('q') => app.should_quit = true,
        KeyCode::Char('a') => {
            // Open item picker
            app.picker_mode = PickerMode::ItemPicker;
            app.picker_search.clear();
            app.picker_selected = 0;
            app.status_msg.clear();
        }
        KeyCode::Char('d') => {
            // Delete selected inventory item
            app.remove_selected_inventory_item();
        }
        KeyCode::Char('e') => app.toggle_inventory_equipped(),
        KeyCode::Char('t') => app.toggle_inventory_attuned(),
        KeyCode::Char('+') => app.update_inventory_quantity(1),
        KeyCode::Char('-') => app.update_inventory_quantity(-1),
        // Currency management:
        //   'c'       — cycle selected currency (PP → GP → EP → SP → CP)
        //   ']' / '[' — increase / decrease selected currency by 1
        //   '}' / '{' — increase / decrease selected currency by 10
        KeyCode::Char('c') => {
            app.currency_selected = (app.currency_selected + 1) % 5;
            let names = ["PP", "GP", "EP", "SP", "CP"];
            app.status_msg = format!("Currency: {}", names[app.currency_selected]);
        }
        KeyCode::Char(']') => app.core.adjust_currency(app.currency_selected, 1),
        KeyCode::Char('[') => app.core.adjust_currency(app.currency_selected, -1),
        KeyCode::Char('}') => app.core.adjust_currency(app.currency_selected, 10),
        KeyCode::Char('{') => app.core.adjust_currency(app.currency_selected, -10),
        KeyCode::Up => {
            if app.selected_list_index > 0 {
                app.selected_list_index -= 1;
            }
        }
        KeyCode::Down => {
            if !app.char_inventory.is_empty()
                && app.selected_list_index + 1 < app.char_inventory.len()
            {
                app.selected_list_index += 1;
            }
        }
        KeyCode::Char('K') => {
            // Shift+K — toggle item detail modal
            let idx = app.selected_list_index;
            if idx < app.char_inventory.len() {
                let inv_item = &app.char_inventory[idx];
                if app.inventory_item_detail_modal.is_some() {
                    app.inventory_item_detail_modal = None;
                } else if let Some(item) = app.all_items.iter().find(|i| i.id == inv_item.item_id) {
                    let name = item.name.clone();
                    let desc = item_description(item);
                    app.content_scroll = 0;
                    app.inventory_item_detail_modal = Some((name, desc));
                }
            }
        }
        _ => {}
    }
}
