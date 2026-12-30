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
    let attack = RollRequest {
        damage: adventure_sheet_core::sheet::dice::DamageRoll::from_text("2d10 Fire"),
        ..app.initiative_roll()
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
