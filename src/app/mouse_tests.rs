use crossterm::event::{Event, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;

use super::*;
use crate::client::ApiClient;
use crate::models::character::{Character, CharacterSpell, InventoryItem};

/// A character sheet on a screen that can be clicked. The address refuses
/// connections, so nothing is saved.
struct Table {
    app: App,
    terminal: Terminal<TestBackend>,
}

impl Table {
    fn new() -> Self {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let client = ApiClient::with_base_url("http://127.0.0.1:1".into());
        let mut app = App::new(client, rt.handle().clone());
        std::mem::forget(rt);
        app.active_character = Some(Character {
            strength: 9,
            dexterity: 16,
            constitution: 14,
            intelligence: 20,
            current_hp: 10,
            max_hp: 30,
            ..Default::default()
        });
        app.active_total_level = Some(5);
        app.active_proficiency_bonus = Some(3);
        app.char_class_name = "Wizard".into();
        app.screen = Screen::CharacterSheet;
        let terminal = Terminal::new(TestBackend::new(120, 36)).unwrap();
        let mut table = Self { app, terminal };
        table.draw();
        table
    }

    fn draw(&mut self) -> String {
        let app = &mut self.app;
        self.terminal.draw(|frame| app.render(frame)).unwrap();
        let buf = self.terminal.backend().buffer();
        buf.area
            .rows()
            .map(|row| row.positions().map(|p| buf[p].symbol()).collect::<String>() + "\n")
            .collect()
    }

    fn mouse(&mut self, kind: MouseEventKind, column: u16, row: u16) {
        self.app.handle_event(Event::Mouse(MouseEvent {
            kind,
            column,
            row,
            modifiers: KeyModifiers::NONE,
        }));
        self.draw();
    }

    /// Where `text` is on the screen, counted from the right for `last`.
    fn find(&mut self, text: &str, last: bool) -> (u16, u16) {
        let screen = self.draw();
        let mut lines: Vec<_> = screen.lines().enumerate().collect();
        if last {
            lines.reverse();
        }
        let found = |(y, line): (usize, &str)| {
            let at = if last {
                line.rfind(text)
            } else {
                line.find(text)
            };
            at.map(|at| (line[..at].chars().count() as u16, y as u16))
        };
        let found = lines.into_iter().find_map(found);
        found.unwrap_or_else(|| panic!("{text:?} is missing:\n{screen}"))
    }

    fn click(&mut self, text: &str) {
        let (x, y) = self.find(text, false);
        self.mouse(MouseEventKind::Down(MouseButton::Left), x, y);
    }

    fn right_click(&mut self, text: &str) {
        let (x, y) = self.find(text, false);
        self.mouse(MouseEventKind::Down(MouseButton::Right), x, y);
    }

    /// The title of the roll on the table, which is closed.
    fn take_roll(&mut self) -> String {
        let dice = self.app.dice.take().expect("dice on the table");
        dice.request.title
    }
}

#[test]
fn a_tab_opens_and_its_rows_roll() {
    let mut table = Table::new();
    table.click("Skills");
    assert!(table.app.sheet_tab == SheetTab::Skills);
    assert!(!table.app.sidebar_focused);
    table.click("Arcana");
    assert_eq!(table.take_roll(), "Arcana check");
    assert_eq!(SKILLS[table.app.selected_list_index].0, "Arcana");
}

#[test]
fn the_numbers_of_the_first_tab_roll() {
    let mut table = Table::new();
    for (text, title) in [
        ("INIT", "Initiative"),
        ("INT  20", "INT check"),
        ("CON +2", "CON save"),
    ] {
        table.click(text);
        assert_eq!(table.take_roll(), title);
    }
    // Rolling spends the die, so the player chooses first.
    table.click("HIT DICE");
    assert!(table.app.dice.is_none());
    assert_eq!(table.app.roll_menu.as_ref().unwrap().query, "Hit die");
}

#[test]
fn a_death_save_is_only_rolled_at_0_hp() {
    let mut table = Table::new();
    table.click("○ ○ ○");
    assert!(table.app.dice.is_none());
    table.app.active_character.as_mut().unwrap().current_hp = 0;
    table.click("○ ○ ○");
    assert_eq!(table.take_roll(), "Death save");
}

#[test]
fn hints_press_their_keys() {
    let mut table = Table::new();
    let (_, bottom) = table.find("navigate", true);
    assert_eq!(bottom, 35);
    let (x, _) = table.find("view", true);
    table.mouse(MouseEventKind::Down(MouseButton::Left), x, bottom);
    assert!(!table.app.sidebar_focused);
    let (x, _) = table.find("back", true);
    table.mouse(MouseEventKind::Down(MouseButton::Left), x, bottom);
    assert!(table.app.sidebar_focused);
    assert!(table.app.screen == Screen::CharacterSheet);
}

#[test]
fn every_key_of_a_double_hint_has_its_own_words() {
    let keys = |keys: &str, label: &str| -> Vec<(u16, u16, KeyCode)> {
        hint_keys(0, keys, Some((keys.chars().count() as u16, label)))
    };
    let (short, long) = (KeyCode::Char('S'), KeyCode::Char('L'));
    assert_eq!(
        keys("S/L", " short/long rest  "),
        [(0, 1, short), (2, 3, long), (3, 9, short), (10, 19, long)]
    );
    assert_eq!(
        keys("[/]", " adjust  "),
        [(0, 1, KeyCode::Char('[')), (2, 3, KeyCode::Char(']'))]
    );
    assert_eq!(
        keys("Esc/Left", " back to menu  "),
        [
            (0, 3, KeyCode::Esc),
            (4, 8, KeyCode::Left),
            (8, 21, KeyCode::Esc)
        ]
    );
    assert_eq!(keys("Type", " to search  "), []);
}

#[test]
fn a_click_beside_a_popup_only_closes_it() {
    let mut table = Table::new();
    table.click("CONDITIONS");
    assert!(table.app.picker_mode == PickerMode::ConditionPicker);
    table.click("Poisoned");
    assert_eq!(table.app.conditions, ["Poisoned"]);
    // This is on the menu, which is under the popup.
    table.click("Spells");
    assert!(table.app.picker_mode == PickerMode::None);
    assert!(table.app.sheet_tab == SheetTab::CoreStats);
}

#[test]
fn dice_are_skipped_and_closed_by_clicks() {
    let mut table = Table::new();
    table.click("INIT");
    let anywhere = |table: &mut Table| table.mouse(MouseEventKind::Down(MouseButton::Left), 0, 0);
    anywhere(&mut table);
    assert!(table.app.dice.as_ref().unwrap().finished);
    table.click("advantage");
    let mode = table.app.dice.as_ref().unwrap().request.mode;
    assert_eq!(mode, crate::app::dice::D20Mode::Advantage);
    anywhere(&mut table);
    anywhere(&mut table);
    assert!(table.app.dice.is_none());
}

#[test]
fn the_wheel_scrolls_what_is_under_the_pointer() {
    let mut table = Table::new();
    table.mouse(MouseEventKind::ScrollDown, 5, 5);
    assert!(table.app.sheet_tab == SheetTab::Skills);
    assert!(table.app.sidebar_focused);
    // The list does not start over at its ends.
    for _ in 0..40 {
        table.mouse(MouseEventKind::ScrollDown, 60, 15);
    }
    assert!(table.app.sheet_tab == SheetTab::Skills);
    assert_eq!(table.app.selected_list_index, SKILLS.len() - 1);
}

#[test]
fn a_spell_without_dice_shows_its_text() {
    let mut table = Table::new();
    let spell = |id: i32, name: &str, text: &str| {
        serde_json::from_value(json!({
            "id": id, "name": name, "source_id": 1, "level": 1, "school": "V",
            "casting_time": [{"number": 1, "unit": "action"}],
            "entries": [text], "classes": [{"name": "Wizard"}],
        }))
        .unwrap()
    };
    table.app.all_spells = vec![
        spell(1, "Burn", "A creature takes {@damage 3d6} fire damage."),
        spell(2, "Glow", "The room is lit."),
    ];
    table.app.char_spells = [1, 2]
        .map(|spell_id| CharacterSpell {
            spell_id,
            is_prepared: true,
            ..Default::default()
        })
        .to_vec();
    table.click("Spells");
    table.click("Glow");
    let (title, text) = table.app.spell_detail_modal.clone().unwrap();
    assert_eq!(title, "Glow");
    assert!(text.contains("The room is lit."), "{text}");
    table.mouse(MouseEventKind::Down(MouseButton::Left), 0, 0);
    assert!(table.app.spell_detail_modal.is_none());

    table.right_click("Burn");
    assert!(table.app.dice.is_none());
    assert_eq!(table.app.spell_detail_modal.clone().unwrap().0, "Burn");
}

#[test]
fn a_switch_of_an_item_belongs_to_its_row() {
    let mut table = Table::new();
    table.app.char_inventory = (1..=3)
        .map(|item_id| InventoryItem {
            id: item_id,
            character_id: Default::default(),
            item_id,
            quantity: 1,
            is_equipped: false,
            is_attuned: false,
            notes: None,
        })
        .collect();
    table.click("Inventory");
    let (x, header) = table.find("Attuned", false);
    let at = Position::new(x, header + 3);
    table.app.mouse.at = Some(at);
    assert_eq!(table.app.mouse.spot().unwrap().1, Click::Switch(1, 't'));
}

#[test]
fn the_hp_popup_can_be_used_with_the_mouse_alone() {
    let mut table = Table::new();
    table.click("10/30");
    for button in ["+10", "+1 "] {
        table.click(button);
    }
    table.click("+ Heal");
    assert!(table.draw().contains("10 → 21"));
    let change = table.app.hp_prompt.unwrap().change();
    assert_eq!(
        change,
        adventure_sheet_core::sheet::combat::HpChange::Heal(11)
    );
    table.click(" save  ");
    assert!(table.app.hp_prompt.is_none());
    // The server does not answer, so the sheet keeps what is saved.
    assert_eq!(table.app.active_character.as_ref().unwrap().current_hp, 10);
    assert!(table.app.status_msg.starts_with("HP not saved"));
}

#[test]
fn only_the_hint_under_the_pointer_lights_up() {
    let mut table = Table::new();
    let (x, y) = table.find("Skills", false);
    table.mouse(MouseEventKind::Moved, x, y);
    let buf = table.terminal.backend().buffer();
    let lit: Vec<u16> = (0..buf.area.height)
        .filter(|&y| (0..buf.area.width).any(|x| buf[(x, y)].bg == HOVER))
        .collect();
    assert_eq!(lit, [y]);
    // Hovering selects nothing.
    assert!(table.app.sheet_tab == SheetTab::CoreStats);
}

#[test]
fn a_spell_row_opens_its_slot_list_and_a_level_click_rolls_it() {
    let mut table = Table::new();
    table.app.all_spells = vec![
        serde_json::from_value(json!({
            "id": 7, "name": "Test Blast", "source_id": 1, "level": 1, "school": "V",
            "casting_time": [{"number": 1, "unit": "action"}],
            "entries": ["Deal {@damage 2d6} Fire damage."],
            "entries_higher_lvl": [{"type": "entries", "entries": ["More: {@scaledamage 1d6|2-9|1d6}."]}],
            "classes": [{"name": "Wizard"}],
        }))
        .unwrap(),
    ];
    table.app.char_spells = vec![CharacterSpell {
        spell_id: 7,
        is_prepared: true,
        ..Default::default()
    }];
    table.app.char_spell_slots = vec![vec![4, 3, 2]; 5];
    table.click("Spells");
    table.click("Test Blast");
    assert!(table.app.dice.is_none());
    assert_eq!(table.app.slot_menu.as_ref().unwrap().options.len(), 3);
    table.click("Level 2");
    assert!(table.app.slot_menu.is_none());
    assert_eq!(table.take_roll(), "Test Blast damage (level 2)");
}

#[test]
fn a_right_click_on_a_condition_shows_what_it_does() {
    let mut table = Table::new();
    table.click("CONDITIONS");
    assert!(table.app.picker_mode == PickerMode::ConditionPicker);
    table.right_click("Prone");
    let row = adventure_sheet_core::sheet::combat::ALL_CONDITIONS
        .iter()
        .position(|c| *c == "Prone")
        .unwrap();
    assert_eq!(table.app.picker_selected, row);
    let (title, _) = table.app.core_stats_detail_modal.clone().unwrap();
    assert_eq!(title, "Prone (2014 rules)");
    assert!(table.draw().contains("Standing up costs"));
    // A click beside the text closes it, and the list stays open.
    table.mouse(MouseEventKind::Down(MouseButton::Left), 0, 0);
    assert!(table.app.core_stats_detail_modal.is_none());
    assert!(table.app.picker_mode == PickerMode::ConditionPicker);
    assert!(table.app.conditions.is_empty());
}

fn press(table: &mut Table, code: KeyCode) {
    table.app.handle_event(Event::Key(KeyEvent::from(code)));
    table.draw();
}

#[test]
fn k_on_core_stats_opens_the_speed_and_only_closing_keys_close_it() {
    let mut table = Table::new();
    table.app.sidebar_focused = false;
    press(&mut table, KeyCode::Char('K'));
    let (title, body) = table.app.core_stats_detail_modal.clone().unwrap();
    assert_eq!(title, "Speed: 30 ft");
    assert!(body.contains("Total: 30 ft"), "{body}");

    press(&mut table, KeyCode::Down);
    assert_eq!(table.app.content_scroll, 1);
    assert!(table.app.core_stats_detail_modal.is_some());

    // The plus key closes the details and does not open the HP popup.
    press(&mut table, KeyCode::Char('+'));
    assert!(table.app.core_stats_detail_modal.is_none());
    assert!(table.app.hp_prompt.is_none());

    press(&mut table, KeyCode::Char('K'));
    press(&mut table, KeyCode::Char('r'));
    assert!(table.app.core_stats_detail_modal.is_none());
    assert!(table.app.dice.is_none());
}

#[test]
fn a_click_on_the_speed_box_opens_it_even_with_the_menu_focused() {
    let mut table = Table::new();
    table.app.sidebar_focused = true;
    table.click("SPEED");
    assert_eq!(
        table
            .app
            .core_stats_detail_modal
            .as_ref()
            .map(|(t, _)| t.as_str()),
        Some("Speed: 30 ft")
    );
}

#[test]
fn c_then_k_still_shows_the_condition() {
    let mut table = Table::new();
    table.app.sidebar_focused = false;
    press(&mut table, KeyCode::Char('c'));
    assert!(table.app.picker_mode == PickerMode::ConditionPicker);
    press(&mut table, KeyCode::Char('K'));
    let (title, _) = table.app.core_stats_detail_modal.clone().unwrap();
    assert!(title.ends_with("rules)"), "{title}");
    assert!(!title.starts_with("Speed"));
}

#[test]
fn the_switch_for_animations_is_always_in_sight() {
    let mut table = Table::new();
    for width in [80, 120] {
        table.terminal = Terminal::new(TestBackend::new(width, 24)).unwrap();
        for tab in 0..SheetTab::ALL.len() {
            table.app.open_sheet_tab(tab);
            for in_menu in [true, false] {
                table.app.sidebar_focused = in_menu;
                table.app.status_msg = "A long message ".repeat(8);
                table.click("m animations on");
                table.click("animations off");
                table.find("animations on", false);
            }
        }
    }
}
