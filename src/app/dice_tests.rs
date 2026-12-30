use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{Terminal, backend::TestBackend};
use serde_json::json;

use super::*;
use crate::app::events::sheet::handle_sheet_key;
use crate::app::ui_state::{Screen, SheetTab};
use crate::client::ApiClient;
use crate::models::character::{Character, CharacterSpell};

/// Level 5, proficiency +3, INT +5, DEX +3, CON +2, 10 of 30 HP. The address
/// refuses connections, so nothing is saved.
fn app() -> App {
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
    app.sidebar_focused = false;
    app
}

#[test]
fn the_exhaustion_row_of_the_conditions_takes_plus_minus_and_enter() {
    use crate::app::ui_state::PickerMode;
    use adventure_sheet_core::sheet::combat::ALL_CONDITIONS;

    let row = |name: &str| ALL_CONDITIONS.iter().position(|c| *c == name).unwrap();
    let mut app = app();
    app.picker_mode = PickerMode::ConditionPicker;

    app.picker_selected = row("Exhaustion");
    press(&mut app, "++");
    assert_eq!(app.exhaustion, 2);
    press(&mut app, "-");
    assert_eq!(app.exhaustion, 1);
    press(&mut app, "\n");
    assert_eq!(app.exhaustion, 0);
    press(&mut app, "\n");
    assert_eq!(app.exhaustion, 1);
    press(&mut app, "-");
    assert_eq!(app.exhaustion, 0);

    // On another row the keys change nothing and are not typed into the search.
    app.picker_selected = row("Poisoned");
    press(&mut app, "++--");
    assert_eq!(app.exhaustion, 0);
    assert!(app.picker_search.is_empty());
    assert!(app.conditions.is_empty());
}

fn press_key(app: &mut App, code: KeyCode) {
    handle_sheet_key(app, KeyEvent::from(code));
}

#[test]
fn k_opens_a_condition_and_only_closing_keys_close_it() {
    use crate::app::ui_state::PickerMode;
    use adventure_sheet_core::sheet::combat::ALL_CONDITIONS;

    let row = ALL_CONDITIONS
        .iter()
        .position(|c| *c == "Poisoned")
        .unwrap();
    let mut app = app();
    app.picker_mode = PickerMode::ConditionPicker;
    app.picker_selected = row;

    press(&mut app, "K");
    let (title, body) = app.core_stats_detail_modal.clone().unwrap();
    assert_eq!(title, "Poisoned (2014 rules)");
    assert!(body.starts_with("• "));

    // Down scrolls the text and leaves the list where it is.
    press_key(&mut app, KeyCode::Down);
    assert_eq!(app.content_scroll, 1);
    assert_eq!(app.picker_selected, row);
    assert!(app.core_stats_detail_modal.is_some());

    // Any other key closes the text; the list stays open on the same row.
    press(&mut app, "z");
    assert!(app.core_stats_detail_modal.is_none());
    assert_eq!(app.picker_selected, row);
    assert_eq!(app.picker_mode, PickerMode::ConditionPicker);
    assert!(app.picker_search.is_empty());

    press(&mut app, "K");
    press_key(&mut app, KeyCode::Esc);
    assert!(app.core_stats_detail_modal.is_none());
    assert_eq!(app.picker_mode, PickerMode::ConditionPicker);
    press_key(&mut app, KeyCode::Esc);
    assert_eq!(app.picker_mode, PickerMode::None);
}

#[test]
fn letters_and_backspace_do_nothing_in_the_conditions_list() {
    use crate::app::ui_state::PickerMode;

    let mut app = app();
    app.picker_mode = PickerMode::ConditionPicker;
    app.picker_selected = 4;
    press(&mut app, "zq");
    press_key(&mut app, KeyCode::Backspace);
    assert_eq!(app.picker_selected, 4);
    assert!(app.picker_search.is_empty());
}

fn add_spell(app: &mut App, id: i32, name: &str, level: i32, text: &str) {
    app.all_spells.push(
        serde_json::from_value(json!({
            "id": id, "name": name, "source_id": 1, "level": level, "school": "V",
            "casting_time": [{"number": 1, "unit": "action"}],
            "entries": [text], "classes": [{"name": "Wizard"}],
        }))
        .unwrap(),
    );
    app.char_spells.push(CharacterSpell {
        spell_id: id,
        is_prepared: true,
        ..Default::default()
    });
}

fn press(app: &mut App, keys: &str) {
    for c in keys.chars() {
        let code = match c {
            '\n' => KeyCode::Enter,
            '\x1b' => KeyCode::Esc,
            c => KeyCode::Char(c),
        };
        handle_sheet_key(app, KeyEvent::from(code));
    }
}

fn screen(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|f| crate::ui::sheet::render(app, f)).unwrap();
    let buf = terminal.backend().buffer();
    (0..height)
        .map(|y| (0..width).map(|x| buf[(x, y)].symbol()).collect::<String>() + "\n")
        .collect()
}

fn request(app: &App) -> &RollRequest {
    &app.dice.as_ref().expect("dice on the table").request
}

#[test]
fn the_result_shows_the_whole_sum() {
    let mut app = app();
    app.start_roll(app.initiative_roll());
    press(&mut app, "\n");
    let dice = app.dice.as_ref().unwrap();
    let rolled = dice.natural().unwrap() as i32;
    assert!((1..=20).contains(&rolled));
    assert_eq!(dice.total(), rolled + 3);
    let text = screen(&mut app, 100, 34);
    let sum = format!("{rolled} + 3 = {}", rolled + 3);
    assert!(text.contains(&sum), "{sum} is missing:\n{text}");
}

#[test]
fn the_animation_ends_by_itself() {
    let mut app = app();
    app.start_roll(app.initiative_roll());
    let mut frames = 0;
    while app.dice_animating() {
        app.tick_dice(1.0 / 30.0);
        frames += 1;
        assert!(frames < 30 * 15, "still rolling after 15 seconds");
    }
    assert!(app.dice.as_ref().unwrap().finished);
    assert_eq!(app.roll_log.len(), 1);
}

#[test]
fn a_mode_picked_by_hand_drops_the_reason_and_again_keeps_it() {
    let mut app = app();
    app.conditions = vec!["Poisoned".into()];
    app.start_roll(app.initiative_roll());
    press(&mut app, "\n");
    assert_eq!(request(&app).mode, D20Mode::Disadvantage);
    assert_eq!(request(&app).mode_note, "Disadvantage: Poisoned");

    press(&mut app, "r");
    assert_eq!(request(&app).mode, D20Mode::Disadvantage);
    assert_eq!(request(&app).mode_note, "Disadvantage: Poisoned");

    press(&mut app, "\na\n");
    assert_eq!(request(&app).mode, D20Mode::Advantage);
    assert_eq!(request(&app).mode_note, "");
}

#[test]
fn advantage_keeps_the_higher_die() {
    let mut app = app();
    app.start_roll(app.initiative_roll());
    press(&mut app, "\na\n");
    let dice = app.dice.as_ref().unwrap();
    let values: Vec<u32> = dice.tray.dice.iter().map(|d| d.final_value).collect();
    assert_eq!(values.len(), 2);
    assert_eq!(dice.natural(), values.iter().copied().max());
    assert_eq!(dice.total(), dice.natural().unwrap() as i32 + 3);
}

#[test]
fn r_rolls_the_selected_skill() {
    let mut app = app();
    app.sheet_tab = SheetTab::Skills;
    app.selected_list_index = 2;
    press(&mut app, "r");
    assert_eq!(request(&app).title, "Arcana check");
    assert_eq!(request(&app).kind, RollKind::D20(5));
}

#[test]
fn a_spell_attack_leads_to_its_damage() {
    let mut app = app();
    add_spell(
        &mut app,
        1,
        "Fire Bolt",
        0,
        "Make a ranged spell attack for {@damage 1d10} Fire damage.",
    );
    app.active_sheet_spellcasting = vec![
        serde_json::from_value(json!({
            "class_id": 1, "class_name": "Wizard", "ability": "int",
            "save_dc": 16, "attack_bonus": 8,
        }))
        .unwrap(),
    ];
    app.sheet_tab = SheetTab::Actions;
    press(&mut app, "r\n");
    assert_eq!(request(&app).title, "Fire Bolt attack");
    assert_eq!(request(&app).kind, RollKind::D20(8));
    press(&mut app, "c\n");
    assert_eq!(request(&app).title, "Fire Bolt critical damage");
    assert_eq!(app.dice.as_ref().unwrap().tray.dice.len(), 2);
}

#[test]
fn the_menu_searches_and_takes_typed_dice() {
    let mut app = app();
    press(&mut app, "Rstealth");
    assert_eq!(app.roll_choices("stealth").len(), 1);
    press(&mut app, "\n");
    assert_eq!(request(&app).title, "Stealth check");
    press(&mut app, "\x1b");
    assert!(app.dice.is_none());
    assert!(app.status_msg.starts_with("Stealth check: "));

    press(&mut app, "R2d6+3\n\n");
    let total = app.dice.as_ref().unwrap().total();
    assert!((5..=15).contains(&total));
}

#[test]
fn letters_in_the_menu_are_not_shortcuts() {
    let mut app = app();
    press(&mut app, "Rsd");
    assert_eq!(app.roll_menu.as_ref().unwrap().query, "sd");
    assert_eq!((app.death_saves_success, app.death_saves_fail), (0, 0));
}

#[test]
fn a_death_save_above_0_hp_marks_nothing() {
    let mut app = app();
    app.start_roll(RollRequest::new("Death save", RollKind::DeathSave));
    press(&mut app, "\n");
    let effect = &app.dice.as_ref().unwrap().effect;
    assert_eq!(effect, "Not at 0 HP, so nothing was marked.");
}

#[test]
fn a_failed_save_leaves_the_sheet_as_it_was() {
    let mut app = app();
    app.active_character.as_mut().unwrap().current_hp = 0;
    app.start_roll(RollRequest::new("Death save", RollKind::DeathSave));
    press(&mut app, "\n");
    let effect = app.dice.as_ref().unwrap().effect.clone();
    assert!(effect.starts_with("Not saved"), "{effect}");
    assert_eq!((app.death_saves_success, app.death_saves_fail), (0, 0));
}

#[test]
fn no_hit_die_is_rolled_without_one_to_spend() {
    let mut app = app();
    let kind = RollKind::HitDie { size: 20, con: 2 };
    app.start_roll(RollRequest::new("Hit die d20", kind));
    assert!(app.dice.is_none());
    assert_eq!(app.status_msg, "No d20 hit dice left.");
}

fn surface() -> Surface {
    Surface {
        size: glam::Vec2::new(1600.0, 900.0),
        panel: (glam::Vec2::new(960.0, 760.0), glam::Vec2::new(640.0, 140.0)),
    }
}

#[test]
fn the_wait_before_a_roll_does_not_skip_its_animation() {
    let mut app = app();
    app.dice = Some(DiceTray::over_app(app.initiative_roll(), surface()));
    // The first tick covers all the time since the last key press.
    app.tick_dice(60.0);
    assert!(app.dice_animating());
}

#[test]
fn a_roll_keeps_its_values_when_bevy_fails() {
    let app = app();
    let mut dice = DiceTray::over_app(app.initiative_roll(), surface());
    let total = dice.total();
    dice.move_to_popup();
    assert!(dice.throw.is_none());
    assert!(!dice.finished, "it rolls in the popup");
    settle(&mut dice.tray);
    assert_eq!(dice.total(), total);
}

#[test]
fn every_key_of_an_attack_is_readable() {
    let mut app = app();
    let initiative = app.initiative_roll();
    let attack = RollRequest {
        damage: adventure_sheet_core::sheet::dice::DamageRoll::from_text("2d10 Fire"),
        ..RollRequest::new(initiative.title, initiative.kind)
    };
    let hit: &[&str] = &["d damage", "c critical"];
    // A natural 20 only offers critical damage.
    for (rolled, damage) in [(10, hit), (20, &["d critical damage"])] {
        let over_app = DiceTray::over_app(attack.clone(), surface());
        let popup = DiceTray::new(attack.clone());
        for (mut dice, width) in [(over_app, 160), (popup, 80)] {
            dice.tray.dice[0].final_value = rolled;
            dice.finished = true;
            app.dice = Some(dice);
            let text = screen(&mut app, width, 45);
            let others = [
                "r again",
                "a advantage",
                "s disadvantage",
                "n normal",
                "Esc close",
            ];
            for key in damage.iter().chain(&others) {
                assert!(text.contains(key), "{key} is missing:\n{text}");
            }
        }
    }
}

fn equip_weapon(app: &mut App, name: &str, dmg1: &str, dmg2: Option<&str>, properties: &[&str]) {
    let mut damage = json!({"dmg1": dmg1, "dmgType": "S"});
    if let Some(dmg2) = dmg2 {
        damage["dmg2"] = json!(dmg2);
    }
    app.all_items.push(
        serde_json::from_value(json!({
            "id": 1, "name": name, "source_id": 1, "type": "M|XPHB",
            "damage": damage, "properties": properties,
        }))
        .unwrap(),
    );
    app.char_inventory.push(
        serde_json::from_value(json!({
            "id": 1, "character_id": uuid::Uuid::nil(), "item_id": 1,
            "quantity": 1, "is_equipped": true, "is_attuned": false,
        }))
        .unwrap(),
    );
}

#[test]
fn v_switches_a_versatile_weapon_between_one_and_two_hands() {
    let mut app = app();
    equip_weapon(&mut app, "Longsword", "1d8", Some("1d10"), &["V|XPHB"]);
    app.sheet_tab = SheetTab::Actions;
    press(&mut app, "r\n");
    assert_eq!(request(&app).title, "Longsword attack");
    // A natural 20 would offer critical damage instead of "d".
    app.dice.as_mut().unwrap().tray.dice[0].final_value = 10;
    assert_eq!(
        request(&app).two_handed.as_ref().unwrap().expr(false),
        "1d10-1"
    );
    assert!(!request(&app).both_hands);
    let natural = app.dice.as_ref().unwrap().natural();
    let text = screen(&mut app, 100, 34);
    assert!(text.contains("v two hands"), "{text}");
    assert!(!text.contains("v one hand"), "{text}");

    press(&mut app, "v");
    assert!(request(&app).both_hands);
    assert_eq!(
        app.dice.as_ref().unwrap().natural(),
        natural,
        "the d20 is not rolled again"
    );
    let text = screen(&mut app, 100, 34);
    assert!(text.contains("Two hands: 1d10-1 Slashing"), "{text}");
    assert!(text.contains("v one hand"), "{text}");

    press(&mut app, "v");
    assert!(!request(&app).both_hands);
    let text = screen(&mut app, 100, 34);
    assert!(text.contains("v two hands"), "{text}");
    press(&mut app, "d\n");
    assert_eq!(request(&app).title, "Longsword damage");
    let dice = app.dice.as_ref().unwrap();
    assert_eq!(dice.tray.dice.len(), 1);
    assert_eq!(dice.tray.dice[0].sides, 8);
    assert_eq!(request(&app).expr(), "1d8-1");
}

#[test]
fn d_rolls_the_two_handed_die_and_critical_doubles_it() {
    let mut hit = app();
    equip_weapon(&mut hit, "Longsword", "1d8", Some("1d10"), &["V|XPHB"]);
    hit.sheet_tab = SheetTab::Actions;
    press(&mut hit, "r\n");
    // A natural 20 would offer critical damage instead of "d".
    hit.dice.as_mut().unwrap().tray.dice[0].final_value = 10;
    press(&mut hit, "vd\n");
    assert_eq!(request(&hit).title, "Longsword two-handed damage");
    let dice = hit.dice.as_ref().unwrap();
    assert_eq!(dice.tray.dice.len(), 1);
    assert_eq!(dice.tray.dice[0].sides, 10);
    assert_eq!(request(&hit).expr(), "1d10-1");

    let mut crit = app();
    equip_weapon(&mut crit, "Longsword", "1d8", Some("1d10"), &["V|XPHB"]);
    crit.sheet_tab = SheetTab::Actions;
    press(&mut crit, "r\n");
    press(&mut crit, "v");
    crit.dice.as_mut().unwrap().tray.dice[0].final_value = 20;
    assert!(crit.dice.as_ref().unwrap().is_critical());
    press(&mut crit, "c\n");
    assert_eq!(request(&crit).title, "Longsword two-handed critical damage");
    let dice = crit.dice.as_ref().unwrap();
    assert_eq!(dice.tray.dice.len(), 2);
    assert!(dice.tray.dice.iter().all(|d| d.sides == 10));
    assert_eq!(request(&crit).expr(), "2d10-1");
}

#[test]
fn v_does_nothing_for_an_unarmed_strike() {
    let mut app = app();
    app.sheet_tab = SheetTab::Actions;
    press(&mut app, "r\n");
    assert_eq!(request(&app).title, "Unarmed Strike attack");
    assert!(request(&app).two_handed.is_none());
    let before = request(&app).clone();
    press(&mut app, "v");
    assert_eq!(request(&app), &before);
    let text = screen(&mut app, 100, 34);
    assert!(!text.contains("v two hands"), "{text}");
    assert!(!text.contains("v one hand"), "{text}");
}

fn press_code(app: &mut App, code: KeyCode) {
    handle_sheet_key(app, KeyEvent::from(code));
}

#[test]
fn a_s_n_roll_the_chosen_skill_with_that_mode() {
    let mut app = app();
    app.sheet_tab = SheetTab::Skills;
    app.selected_list_index = 2;
    press(&mut app, "A");
    assert_eq!(request(&app).title, "Arcana check");
    assert_eq!(request(&app).mode, D20Mode::Advantage);
    assert_eq!(request(&app).mode_note, "");
    press(&mut app, "\x1b");
    press(&mut app, "S");
    assert_eq!(request(&app).mode, D20Mode::Disadvantage);
    press(&mut app, "\x1b");
    press(&mut app, "N");
    assert_eq!(request(&app).mode, D20Mode::Normal);
}

#[test]
fn a_s_n_work_on_a_skill_while_poisoned_and_r_still_follows_it() {
    let mut app = app();
    app.conditions = vec!["Poisoned".into()];
    app.sheet_tab = SheetTab::Skills;
    app.selected_list_index = 2;
    press(&mut app, "A");
    assert_eq!(request(&app).mode, D20Mode::Advantage);
    assert_eq!(request(&app).mode_note, "");
    press(&mut app, "\x1b");
    press(&mut app, "N");
    assert_eq!(request(&app).mode, D20Mode::Normal);
    press(&mut app, "\x1b");
    press(&mut app, "r");
    assert_eq!(request(&app).mode, D20Mode::Disadvantage);
    assert_eq!(request(&app).mode_note, "Disadvantage: Poisoned");
}

#[test]
fn a_on_a_weapon_attack_rolls_with_advantage() {
    let mut app = app();
    equip_weapon(&mut app, "Longsword", "1d8", None, &[]);
    app.sheet_tab = SheetTab::Actions;
    press(&mut app, "A");
    assert_eq!(request(&app).title, "Longsword attack");
    assert_eq!(request(&app).mode, D20Mode::Advantage);
}

#[test]
fn a_on_a_damage_row_rolls_the_same_as_r() {
    let damage_spell = |app: &mut App| {
        add_spell(app, 2, "Test Blast", 0, "Deal {@damage 2d6} Fire damage.");
        app.sheet_tab = SheetTab::Spells;
    };
    let mut with_a = app();
    damage_spell(&mut with_a);
    press(&mut with_a, "A");
    let mut with_r = app();
    damage_spell(&mut with_r);
    press(&mut with_r, "r");
    let (a, r) = (request(&with_a), request(&with_r));
    assert!(matches!(a.kind, RollKind::Damage(_)), "{:?}", a.kind);
    assert_eq!(a, r);
}

#[test]
fn s_on_core_stats_is_still_the_short_rest_not_a_roll() {
    let mut app = app();
    app.sheet_tab = SheetTab::CoreStats;
    press(&mut app, "S");
    assert!(app.dice.is_none());
    assert!(app.roll_menu.is_none());
}

#[test]
fn tab_and_shift_tab_cycle_the_mode_of_the_list() {
    let mut app = app();
    press(&mut app, "R");
    let mode = |app: &App| app.roll_menu.as_ref().unwrap().mode;
    assert_eq!(mode(&app), None);
    press_code(&mut app, KeyCode::Tab);
    assert_eq!(mode(&app), Some(D20Mode::Advantage));
    press_code(&mut app, KeyCode::Tab);
    assert_eq!(mode(&app), Some(D20Mode::Disadvantage));
    press_code(&mut app, KeyCode::Tab);
    assert_eq!(mode(&app), Some(D20Mode::Normal));
    press_code(&mut app, KeyCode::Tab);
    assert_eq!(mode(&app), None);
    press_code(&mut app, KeyCode::BackTab);
    assert_eq!(mode(&app), Some(D20Mode::Normal));
    press_code(&mut app, KeyCode::BackTab);
    assert_eq!(mode(&app), Some(D20Mode::Disadvantage));
    press_code(&mut app, KeyCode::BackTab);
    assert_eq!(mode(&app), Some(D20Mode::Advantage));
    press_code(&mut app, KeyCode::BackTab);
    assert_eq!(mode(&app), None);
}

#[test]
fn enter_rolls_with_the_chosen_mode_and_auto_follows_conditions() {
    let mut app = app();
    app.conditions = vec!["Poisoned".into()];
    press(&mut app, "R");
    press(&mut app, "initiative");
    assert_eq!(app.menu_choices()[0].mode, D20Mode::Disadvantage);
    assert_eq!(app.menu_choices()[0].mode_note, "Disadvantage: Poisoned");

    press_code(&mut app, KeyCode::Tab);
    assert_eq!(app.menu_choices()[0].mode, D20Mode::Advantage);
    assert_eq!(app.menu_choices()[0].mode_note, "");
    press(&mut app, "\n");
    assert_eq!(request(&app).title, "Initiative");
    assert_eq!(request(&app).mode, D20Mode::Advantage);
    assert_eq!(request(&app).mode_note, "");
}

#[test]
fn typed_dice_ignore_the_mode() {
    let mut app = app();
    press(&mut app, "R");
    press_code(&mut app, KeyCode::Tab);
    press(&mut app, "2d6+3\n\n");
    assert!(matches!(request(&app).kind, RollKind::Custom(_)));
    assert_eq!(request(&app).mode, D20Mode::Normal);
    let total = app.dice.as_ref().unwrap().total();
    assert!((5..=15).contains(&total));
}

#[test]
fn the_list_names_the_mode_in_one_word_without_cutting_it() {
    let mut app = app();
    press(&mut app, "R");
    press(&mut app, "stealth");
    press_code(&mut app, KeyCode::Tab);
    press_code(&mut app, KeyCode::Tab);
    let text = screen(&mut app, 100, 34);
    assert!(text.contains("Roll, d20 disadvantage"), "{text}");
    assert!(text.contains("Tab mode"), "{text}");
    assert!(!text.contains("with Disadvantage"), "{text}");
    assert!(
        text.lines()
            .any(|l| l.contains("Stealth check") && l.contains("disadvantage")),
        "{text}"
    );
}

#[test]
fn esc_back_stays_visible_at_120_columns_on_the_three_tabs() {
    let mut app = app();
    for (tab, esc) in [
        (SheetTab::Skills, "Esc/Left"),
        (SheetTab::Actions, "Esc back"),
        (SheetTab::Spells, "Esc back"),
    ] {
        app.sheet_tab = tab;
        let text = screen(&mut app, 120, 34);
        assert!(text.contains(esc), "{esc}:\n{text}");
    }
}

/// A prepared spell of `level` that deals 2d6 and one more 1d6 per level above it.
/// `attack` makes it a spell attack, so it is on the attack table too.
fn add_blast(app: &mut App, id: i32, level: i32, attack: bool) {
    let verb = if attack {
        "Make a ranged spell attack for"
    } else {
        "Deal"
    };
    app.all_spells.push(
        serde_json::from_value(json!({
            "id": id, "name": "Test Blast", "source_id": 1, "level": level, "school": "V",
            "casting_time": [{"number": 1, "unit": "action"}],
            "entries": [format!("{verb} {{@damage 2d6}} Fire damage.")],
            "entries_higher_lvl": [{"type": "entries", "entries": ["More: {@scaledamage 1d6|2-9|1d6}."]}],
            "classes": [{"name": "Wizard"}],
        }))
        .unwrap(),
    );
    app.char_spells.push(CharacterSpell {
        spell_id: id,
        is_prepared: true,
        ..Default::default()
    });
}

/// Slots of levels 1 to 3: four, three and two of them.
fn with_slots(app: &mut App) {
    app.char_spell_slots = vec![vec![4, 3, 2]; 5];
}

#[test]
fn a_spell_with_one_slot_level_rolls_at_once() {
    let mut app = app();
    add_blast(&mut app, 7, 1, false);
    app.char_spell_slots = vec![vec![0, 0, 2]; 5];
    app.sheet_tab = SheetTab::Spells;
    press(&mut app, "r");
    assert!(app.slot_menu.is_none());
    assert_eq!(request(&app).title, "Test Blast damage (level 3)");
    assert_eq!(request(&app).expr(), "4d6");
}

#[test]
fn several_slot_levels_open_a_list_and_a_digit_rolls_at_once() {
    let mut app = app();
    add_blast(&mut app, 7, 1, false);
    with_slots(&mut app);
    app.sheet_tab = SheetTab::Spells;
    press(&mut app, "r");
    assert!(app.dice.is_none());
    let menu = app.slot_menu.as_ref().expect("the list of levels");
    let levels: Vec<i32> = menu.options.iter().map(|(c, _)| c.level).collect();
    assert_eq!(levels, [1, 2, 3]);
    assert_eq!(menu.selected, 0);

    press(&mut app, "3");
    assert!(app.slot_menu.is_none());
    assert_eq!(request(&app).title, "Test Blast damage (level 3)");
}

#[test]
fn enter_rolls_the_chosen_level_and_esc_closes_the_list() {
    let mut app = app();
    add_blast(&mut app, 7, 1, false);
    with_slots(&mut app);
    app.sheet_tab = SheetTab::Spells;
    press(&mut app, "r");
    press(&mut app, "\x1b");
    assert!(app.slot_menu.is_none());
    assert!(app.dice.is_none());

    press(&mut app, "r");
    press_code(&mut app, KeyCode::Down);
    press(&mut app, "\n");
    assert_eq!(request(&app).title, "Test Blast damage (level 2)");
}

#[test]
fn the_list_shows_each_level_with_the_slots_left() {
    let mut app = app();
    add_blast(&mut app, 7, 1, false);
    with_slots(&mut app);
    app.sheet_tab = SheetTab::Spells;
    press(&mut app, "r");
    let text = screen(&mut app, 100, 34);
    assert!(text.contains("Level 1"), "{text}");
    assert!(text.contains("2/2 slots"), "{text}");
    assert!(
        text.contains("Up/Down select  Enter roll  Esc close"),
        "{text}"
    );
}

#[test]
fn a_cantrip_rolls_at_once_without_a_list() {
    let mut app = app();
    add_spell(
        &mut app,
        3,
        "Test Ray",
        0,
        "Deal {@damage 1d10} Fire damage.",
    );
    with_slots(&mut app);
    app.sheet_tab = SheetTab::Spells;
    press(&mut app, "r");
    assert!(app.slot_menu.is_none());
    assert_eq!(request(&app).expr(), "1d10");
}

#[test]
fn a_mode_picked_before_the_list_goes_to_every_level() {
    let mut app = app();
    add_blast(&mut app, 7, 1, true);
    with_slots(&mut app);
    attack_spellcasting(&mut app);
    app.sheet_tab = SheetTab::Actions;
    press(&mut app, "A");
    let menu = app.slot_menu.as_ref().expect("the list of levels");
    assert!(
        menu.options
            .iter()
            .all(|(_, request)| request.mode == D20Mode::Advantage)
    );
}

/// Gives the character a spell attack bonus of +8, as a Wizard with INT 20 has.
fn attack_spellcasting(app: &mut App) {
    app.active_sheet_spellcasting = vec![
        serde_json::from_value(json!({
            "class_id": 1, "class_name": "Wizard", "ability": "int",
            "save_dc": 16, "attack_bonus": 8,
        }))
        .unwrap(),
    ];
}

#[test]
fn an_attack_spell_on_the_actions_tab_offers_the_same_levels() {
    let mut app = app();
    add_blast(&mut app, 7, 1, true);
    with_slots(&mut app);
    attack_spellcasting(&mut app);
    app.sheet_tab = SheetTab::Actions;
    press(&mut app, "r");
    let menu = app.slot_menu.as_ref().expect("the list of levels");
    let titles: Vec<&str> = menu.options.iter().map(|(_, r)| r.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "Test Blast attack",
            "Test Blast attack (level 2)",
            "Test Blast attack (level 3)",
        ]
    );
}

#[test]
fn critical_damage_of_an_upcast_attack_keeps_the_spell_name() {
    let mut app = app();
    add_blast(&mut app, 7, 1, true);
    with_slots(&mut app);
    attack_spellcasting(&mut app);
    app.sheet_tab = SheetTab::Actions;
    press(&mut app, "r2\n");
    press(&mut app, "c\n");
    assert_eq!(request(&app).title, "Test Blast critical damage");
    // Level 2 is 3d6 (2d6 and one more 1d6), and a critical hit doubles it.
    assert_eq!(request(&app).expr(), "6d6");
}

#[test]
fn the_popup_fits_any_terminal() {
    let mut app = app();
    app.start_roll(app.initiative_roll());
    press(&mut app, "\n");
    for (width, height) in [(200, 60), (80, 24), (40, 14), (20, 5)] {
        screen(&mut app, width, height);
    }
    app.dice = None;
    app.open_roll_menu();
    for (width, height) in [(200, 60), (80, 24), (40, 14), (20, 5)] {
        screen(&mut app, width, height);
    }
}
