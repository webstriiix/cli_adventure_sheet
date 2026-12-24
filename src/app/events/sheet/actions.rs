use crate::app::App;
use adventure_sheet_core::sheet::actions_view::ActionRow;
use adventure_sheet_core::sheet::actions_view::ActionsSubTab;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::ListState;

/// Switch sub-tab and put the cursor back on the first row.
pub fn select_sub_tab(app: &mut App, tab: ActionsSubTab) {
    app.actions_sub_tab = tab;
    app.content_scroll = 0;
    app.actions_list_state = ListState::default().with_selected(Some(0));
}

fn move_cursor(app: &mut App, down: bool) {
    let len = app
        .action_rows(app.actions_sub_tab)
        .iter()
        .filter(|r| r.is_selectable())
        .count();
    if len == 0 {
        return;
    }
    let cur = app.actions_list_state.selected().unwrap_or(0).min(len - 1);
    let step = if down { 1 } else { len - 1 };
    let next = (cur + step) % len;
    app.actions_list_state.select(Some(next));
}

pub fn handle_actions_key(app: &mut App, key: KeyEvent) {
    // If a detail modal is open, Up/Down scrolls, any other key closes it
    if app.actions_detail_modal.is_some() {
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
                app.actions_detail_modal = None;
            }
        }
        return;
    }

    // Check for Shift+K first so it isn't swallowed by regular 'k' (Up)
    if key.code == KeyCode::Char('K')
        || (key.code == KeyCode::Char('k') && key.modifiers.contains(KeyModifiers::SHIFT))
    {
        open_action_detail_modal(app);
        return;
    }

    match key.code {
        KeyCode::Esc => app.sidebar_focused = true,
        // Sub-tab navigation always on Left/Right
        KeyCode::Left => {
            let tab = match app.actions_sub_tab {
                ActionsSubTab::All => ActionsSubTab::All,
                ActionsSubTab::Attack => ActionsSubTab::All,
                ActionsSubTab::Action => ActionsSubTab::Attack,
                ActionsSubTab::BonusAction => ActionsSubTab::Action,
                ActionsSubTab::Reaction => ActionsSubTab::BonusAction,
                ActionsSubTab::Other => ActionsSubTab::Reaction,
                ActionsSubTab::LimitedUse => ActionsSubTab::Other,
            };
            select_sub_tab(app, tab);
        }
        KeyCode::Right => {
            let tab = match app.actions_sub_tab {
                ActionsSubTab::All => ActionsSubTab::Attack,
                ActionsSubTab::Attack => ActionsSubTab::Action,
                ActionsSubTab::Action => ActionsSubTab::BonusAction,
                ActionsSubTab::BonusAction => ActionsSubTab::Reaction,
                ActionsSubTab::Reaction => ActionsSubTab::Other,
                ActionsSubTab::Other => ActionsSubTab::LimitedUse,
                ActionsSubTab::LimitedUse => ActionsSubTab::LimitedUse,
            };
            select_sub_tab(app, tab);
        }
        KeyCode::Up => move_cursor(app, false),
        KeyCode::Down => move_cursor(app, true),
        // Spend a use with '-'
        KeyCode::Char('-') | KeyCode::Char('_') => {
            change_limited_use(app, -1);
        }
        // Recover a use with '+'
        KeyCode::Char('+') | KeyCode::Char('=') => {
            change_limited_use(app, 1);
        }
        KeyCode::Char('q') => app.should_quit = true,
        _ => {}
    }
}

/// Open the detail popup for the selected row.
pub fn open_action_detail_modal(app: &mut App) {
    let detail = app
        .selected_action_row()
        .and_then(|row| app.action_row_detail(&row));
    if let Some(detail) = detail {
        app.content_scroll = 0;
        app.actions_detail_modal = Some(detail);
    }
}

/// Adjust the uses left of the selected feature by `delta` (−1 to spend, +1 to
/// recover) and save it.
pub fn change_limited_use(app: &mut App, delta: i32) {
    if let Some(ActionRow::Feature(feature)) = app.selected_action_row() {
        app.core.change_limited_use(feature, delta);
    }
}

/// Whether the uses of the selected feature are counted on this computer only.
pub fn counts_here(app: &App) -> bool {
    let Some(ActionRow::Feature(feature)) = app.selected_action_row() else {
        return false;
    };
    let uses = feature.uses.or(feature.shares.map(|s| s.uses));
    uses.is_some_and(|uses| !uses.on_server)
}
