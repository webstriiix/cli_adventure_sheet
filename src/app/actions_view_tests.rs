use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{Terminal, backend::TestBackend};

use super::*;
use crate::app::events::sheet::handle_sheet_key;
use crate::models::actions::ActionEntry;
use adventure_sheet_core::sheet::actions_view::{ActionRow, FeatureRow};
use adventure_sheet_core::sheet::test_sheets::{self, entry};

/// The app with this character on the Actions tab.
fn showing(core: Core) -> App {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut app = App::new(ApiClient::new(), rt.handle().clone());
    app.core = core;
    app.screen = Screen::CharacterSheet;
    app.sheet_tab = SheetTab::Actions;
    app.sidebar_focused = false;
    app
}

fn wizard() -> App {
    showing(test_sheets::wizard())
}

fn biru() -> App {
    showing(test_sheets::biru())
}

fn features(app: &App) -> Vec<FeatureRow> {
    app.action_rows(app.actions_sub_tab)
        .into_iter()
        .filter_map(|r| match r {
            ActionRow::Feature(f) => Some(f),
            _ => None,
        })
        .collect()
}

fn screen(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| crate::ui::sheet::render(app, f)).unwrap();
    let buf = terminal.backend().buffer();
    (0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
        .collect()
}

#[test]
fn compendium_actions_become_one_compact_list() {
    let mut app = wizard();
    let text = screen(&mut app, 144, 50);
    assert!(text.contains("Attack, Dash, Disengage, Dodge, Grapple"));
    for noise in ["Activate an Item", "Disarm", "(PHB)", "(DMG)"] {
        assert!(!text.contains(noise), "{noise} must not be listed:\n{text}");
    }
}

#[test]
fn limited_use_counter_changes_the_selected_feature() {
    let mut app = wizard();
    app.char_actions.as_mut().unwrap().limited_use = vec![
        ActionEntry {
            max_uses: Some(2),
            ..entry("Channel Divinity", "Cleric")
        },
        ActionEntry {
            max_uses: Some(25),
            ..entry("Lay on Hands", "Paladin")
        },
    ];
    app.actions_sub_tab = ActionsSubTab::LimitedUse;
    let names: Vec<String> = features(&app).into_iter().map(|f| f.name).collect();
    assert_eq!(
        names,
        ["Arcane Recovery", "Channel Divinity", "Lay on Hands"]
    );

    for key in [KeyCode::Down, KeyCode::Down, KeyCode::Char('-')] {
        handle_sheet_key(&mut app, KeyEvent::from(key));
    }
    let limited = &app.char_actions.as_ref().unwrap().limited_use;
    assert_eq!(limited[0].current_uses, None);
    assert_eq!(limited[1].current_uses, Some(24));
}

#[test]
fn detail_popup_matches_the_selected_row() {
    let mut app = wizard();
    // Fire Bolt, Fireball, Unarmed Strike, then the combat actions.
    for _ in 0..3 {
        handle_sheet_key(&mut app, KeyEvent::from(KeyCode::Down));
    }
    handle_sheet_key(&mut app, KeyEvent::from(KeyCode::Char('K')));
    let (title, text) = app.actions_detail_modal.clone().expect("popup open");
    assert_eq!(title, "Actions in Combat");
    assert!(text.contains("Dash rules from XPHB"), "2024 rules win");
}

#[test]
fn the_cursor_stays_visible_on_a_small_terminal() {
    let mut app = wizard();
    let last = app
        .action_rows(app.actions_sub_tab)
        .iter()
        .filter(|r| r.is_selectable())
        .count()
        - 1;
    for _ in 0..last {
        handle_sheet_key(&mut app, KeyEvent::from(KeyCode::Down));
        let text = screen(&mut app, 90, 24);
        assert!(text.contains("│> "), "cursor scrolled away:\n{text}");
    }
    // Wrapping back to the top shows the group heading again.
    handle_sheet_key(&mut app, KeyEvent::from(KeyCode::Down));
    assert!(screen(&mut app, 90, 24).contains("Attacks per Action: 1"));
}

fn find(app: &App, name: &str) -> FeatureRow {
    features(app)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"))
}

/// Put the cursor on a feature of the current sub-tab and press a key.
fn press_on(app: &mut App, name: &str, key: char) {
    let index = app
        .action_rows(app.actions_sub_tab)
        .iter()
        .filter(|r| r.is_selectable())
        .position(|r| matches!(r, ActionRow::Feature(f) if f.name == name))
        .unwrap();
    app.actions_list_state.select(Some(index));
    handle_sheet_key(app, KeyEvent::from(KeyCode::Char(key)));
}

#[test]
fn features_share_the_perfect_plan_dice() {
    let mut app = biru();
    let left = |app: &App, name: &str| find(app, name).shares.unwrap().uses.current;
    assert_eq!(find(&app, "Perfect Plan").shares, None);
    assert_eq!(find(&app, "Contingency Plan").shares.unwrap().regain, 3);
    assert_eq!(find(&app, "Analyze").shares.unwrap().regain, 0);

    // With a full pool Contingency Plan would be wasted.
    press_on(&mut app, "Contingency Plan", '-');
    assert_eq!(find(&app, "Contingency Plan").uses.unwrap().current, 1);

    // Perfect Plan and Analyze spend the same dice.
    for _ in 0..3 {
        press_on(&mut app, "Perfect Plan", '-');
    }
    press_on(&mut app, "Analyze", '-');
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().current, 1);
    assert_eq!(left(&app, "Analyze"), 1);
    assert_eq!(left(&app, "Contingency Plan"), 1);

    // Contingency Plan spends its own use and gives three dice back.
    press_on(&mut app, "Contingency Plan", '-');
    assert_eq!(find(&app, "Contingency Plan").uses.unwrap().current, 0);
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().current, 4);
    press_on(&mut app, "Contingency Plan", '-');
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().current, 4);

    let text = screen(&mut app, 144, 70);
    assert!(
        text.contains("Perfect Plan  [x][ ][ ][ ][ ] d4 / Long Rest"),
        "{text}"
    );
    assert!(text.contains("Shares Perfect Plan dice [x][ ][ ][ ][ ] d4 • regains 3"));

    // The counters survive a restart, a short rest, but not a long rest.
    let id = app.active_character.as_ref().unwrap().id;
    app.refill_local_uses(false);
    assert_eq!(app.storage.load_spent_uses(id)["Perfect Plan"], 1);
    app.refill_local_uses(true);
    assert!(app.storage.load_spent_uses(id).is_empty());
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().current, 5);
}
