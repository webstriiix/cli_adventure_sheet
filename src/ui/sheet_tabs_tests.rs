//! Spells, Prof. & Training and Background tabs for a multiclass character:
//! a Wizard 5 / Tactician 3 whose class and background exist in two editions.

use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use serde_json::json;

use crate::app::App;
use crate::client::ApiClient;
use crate::models::character::CharacterSpell;
use crate::models::character_sheet::SheetSpellcasting;

const WIZARD: i32 = 7;
const TACTICIAN: i32 = 5;

fn class(id: i32, name: &str, extra: serde_json::Value) -> crate::models::compendium::Class {
    let mut value = json!({
        "id": id, "name": name, "source_slug": "XPHB", "hit_die": 6,
        "proficiency_saves": ["int", "wis"], "spellcasting_ability": null,
        "caster_progression": null, "weapon_proficiencies": ["simple"],
        "armor_proficiencies": [], "skill_choices": [], "starting_equipment": [],
        "multiclass_requirements": null, "class_table": null, "additional_spells": null,
        "subclass_title": null, "edition": null,
    });
    value
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    serde_json::from_value(value).unwrap()
}

fn biru() -> App {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut app = App::new(ApiClient::new(), rt.handle().clone());

    app.classes = vec![
        // The 2014 class shares the name and must not be picked.
        class(
            6,
            "Wizard",
            json!({"source_slug": "PHB", "weapon_proficiencies": ["{@item dagger|phb|daggers}"]}),
        ),
        class(
            WIZARD,
            "Wizard",
            json!({"spellcasting_ability": "int", "caster_progression": "full"}),
        ),
        class(
            TACTICIAN,
            "Tactician",
            json!({
                "armor_proficiencies": ["light"],
                "weapon_proficiencies": ["simple", "rapier|phb"],
                "multiclass_requirements": {"proficienciesGained": {
                    "armor": ["light"], "weapons": ["simple"], "tools": [{"anyTool": 1}],
                }},
            }),
        ),
    ];
    let taken = |class_id: i32, level: i32, is_primary: bool| {
        serde_json::from_value(json!({
            "id": class_id, "character_id": uuid::Uuid::nil(), "class_id": class_id,
            "level": level, "is_primary": is_primary, "subclass_id": null,
        }))
        .unwrap()
    };
    // Stored order does not decide which class is the primary one.
    app.char_classes = vec![taken(TACTICIAN, 3, false), taken(WIZARD, 5, true)];

    let background = |id: i32, slug: &str, tools: serde_json::Value| {
        serde_json::from_value(json!({
            "id": id, "name": "Sage", "source_id": 1, "source_slug": slug,
            "skill_proficiencies": [{"arcana": true}], "tool_proficiencies": tools,
            "language_count": 0, "starting_equipment": null,
            "entries": ["You studied.", {"type": "list", "items": [
                {"type": "item", "name": "Feat:", "entry": "{@feat Magic Initiate|XPHB} (Wizard)"},
            ]}, {"type": "entries", "name": "Feature: Researcher", "entries": ["You know where to look."]},
            {"type": "entries", "name": "Suggested Characteristics", "entries": ["Sages are odd."]}],
        }))
        .unwrap()
    };
    app.backgrounds = vec![
        background(135, "PHB", json!(null)),
        background(136, "XPHB", json!([{"calligrapher's supplies": true}])),
    ];

    app.active_character = Some(crate::models::character::Character {
        intelligence: 20,
        wisdom: 14,
        background_id: Some(136),
        notes: Some("Alignment: Chaotic Good".into()),
        languages: Some(vec!["Draconic".into()]),
        ..Default::default()
    });
    app.char_class_name = "Wizard".into();
    app.active_class_id = WIZARD;
    app.active_total_level = Some(8);
    app.active_proficiency_bonus = Some(3);
    app
}

fn draw(render: impl FnOnce(&mut ratatui::Frame, Rect)) -> String {
    let mut terminal = Terminal::new(TestBackend::new(100, 45)).unwrap();
    terminal.draw(|f| render(f, f.area())).unwrap();
    let buffer = terminal.backend().buffer().clone();
    (0..45)
        .map(|y| {
            let row: String = (0..100).map(|x| buffer[(x, y)].symbol()).collect();
            row.trim_end().to_string() + "\n"
        })
        .collect()
}

#[test]
fn proficiencies_come_from_every_class_and_the_right_edition() {
    let app = biru();
    let screen = draw(|f, area| super::sheet::proficiency::render(&app, f, area));
    for expected in [
        "● Intelligence +8, ● Wisdom +5",
        "Tactician       Light Armor",
        "Wizard          Simple Weapons",
        "Background      Calligrapher's Supplies",
        "Tactician: choose 1 × any tool",
        "Common, Draconic",
    ] {
        assert!(
            screen.contains(expected),
            "missing {expected:?} in\n{screen}"
        );
    }
    // Only the primary class grants its full weapon list.
    assert!(!screen.contains("Rapier"), "{screen}");
    assert!(!screen.contains("Daggers"), "{screen}");
}

#[test]
fn background_shows_grants_features_and_characteristics() {
    let app = biru();
    let screen = draw(|f, area| super::sheet::background_info::render(&app, f, area));
    for expected in [
        "Sage (XPHB)",
        "You studied.",
        "Magic Initiate (Wizard)",
        "Calligrapher's Supplies",
        "FEATURE: RESEARCHER",
        "You know where to look.",
        "Alignment       Chaotic Good",
    ] {
        assert!(
            screen.contains(expected),
            "missing {expected:?} in\n{screen}"
        );
    }
    assert!(!screen.contains("Sages are odd."), "{screen}");
}

#[test]
fn info_tabs_scroll_no_further_than_their_last_line() {
    let mut app = biru();
    let area = Rect::new(0, 0, 100, 10);
    draw(|f, _| super::sheet::proficiency::render(&app, f, area));
    let last = app.content_scroll_max.get();
    assert!(last > 0);
    for _ in 0..last + 20 {
        crate::app::events::sheet::common::scroll_info_down(&mut app);
    }
    assert_eq!(app.content_scroll, last);
}

#[test]
fn offline_slots_follow_the_caster_level_not_the_total_level() {
    let app = biru();
    // Wizard 5, not level 8: no 4th-level slots.
    let slots: Vec<u8> = (0..4).map(|i| app.spell_slots_max_for_slot(i)).collect();
    assert_eq!(slots, [4, 3, 2, 0]);
    // The "int" abbreviation is Intelligence.
    assert_eq!(app.spell_save_dc(), Some(16));
}

#[test]
fn backend_slots_win_over_derived_ones() {
    let mut app = biru();
    app.char_spellcasting_slots = Some(
        serde_json::from_value(json!({"slots": [
            {"level": 1, "max": 4}, {"level": 2, "max": 3}, {"level": 3, "max": 3},
        ], "pact_magic": null}))
        .unwrap(),
    );
    let slots: Vec<u8> = (0..4).map(|i| app.spell_slots_max_for_slot(i)).collect();
    assert_eq!(slots, [4, 3, 3, 0]);
}

#[test]
fn a_spell_is_cast_with_the_class_that_granted_it() {
    let mut app = biru();
    let casting = |class_id: i32, name: &str, attack_bonus: i32| SheetSpellcasting {
        class_id: Some(class_id),
        class_name: name.into(),
        ability: "int".into(),
        save_dc: 8 + attack_bonus,
        attack_bonus,
    };
    app.active_sheet_spellcasting = vec![
        casting(WIZARD, "Wizard", 8),
        casting(TACTICIAN, "Tactician (Scholar)", 5),
    ];
    let spell = |source_type: &str, class_id: Option<i32>| CharacterSpell {
        source_type: source_type.into(),
        source_class_id: class_id,
        ..Default::default()
    };
    let subclass = spell("subclass", Some(TACTICIAN));
    assert_eq!(app.spell_cast_stats(&subclass), Some((5, 13)));
    let wizard = spell("class", Some(WIZARD));
    assert_eq!(app.spell_cast_stats(&wizard), Some((8, 16)));
    assert_eq!(app.spell_source_label(&wizard), "Wizard");
    // Two casting classes: a spell added by hand belongs to neither.
    assert_eq!(app.spell_source_label(&spell("manual", None)), "Manual");
}

#[test]
fn stored_weapon_proficiencies_are_listed_too() {
    let mut app = biru();
    app.char_proficiencies = ["rapier", "simple"]
        .into_iter()
        .map(|name| {
            serde_json::from_value(json!({
                "id": 1, "character_id": uuid::Uuid::nil(), "category": "weapon",
                "name": name, "proficiency_type": "proficiency", "source": "manual",
            }))
            .unwrap()
        })
        .collect();
    let screen = draw(|f, area| super::sheet::proficiency::render(&app, f, area));
    assert!(screen.contains("Other           Rapier\n"), "{screen}");
}

#[test]
fn offline_slots_count_a_casting_subclass() {
    let mut app = biru();
    app.char_class_sections = vec![adventure_sheet_core::ClassFeatureSection {
        class_name: "Tactician".into(),
        class_level: 3,
        subclass_name: "Scholar".into(),
        features: Vec::new(),
        subclass_features: vec![
            serde_json::from_value(json!({
                "id": 1, "name": "Spellcasting", "source_slug": "X",
                "subclass_short_name": "Scholar", "subclass_source": "X",
                "class_name": "Tactician", "level": 3, "header": null, "entries": [],
            }))
            .unwrap(),
        ],
    }];
    let slots: Vec<u8> = (0..4).map(|i| app.spell_slots_max_for_slot(i)).collect();
    assert_eq!(slots, [4, 3, 3, 0]);
}

#[test]
fn every_class_has_its_own_hit_dice() {
    let mut app = biru();
    app.classes[2].hit_die = 8;
    app.hit_dice_used = [1, 2, 0, 0];
    assert_eq!(app.hit_dice(), [(6, 5, 1), (8, 3, 2)]);
    let screen = draw(|f, area| super::sheet::core_stats::render(&app, f, area));
    assert!(screen.contains("▸4/5 d6 1/3 d8"), "{screen}");

    // Two classes with the same die share one pool.
    app.classes[2].hit_die = 6;
    assert_eq!(app.hit_dice(), [(6, 8, 1)]);
}

#[test]
fn hit_die_keys_spend_the_selected_die_up_to_its_own_total() {
    use crossterm::event::{KeyCode, KeyEvent};
    let mut app = biru();
    app.classes[2].hit_die = 8;
    // Without a character nothing is sent to the backend.
    app.active_character = None;
    let press = |app: &mut App, c: char| {
        crate::app::events::sheet::handle_core_stats_key(app, KeyEvent::from(KeyCode::Char(c)))
    };
    press(&mut app, 'h');
    assert_eq!(app.hit_dice_used, [1, 0, 0, 0]);
    press(&mut app, 'H');
    for _ in 0..3 {
        press(&mut app, 'h');
    }
    assert_eq!(app.hit_dice_used, [1, 3, 0, 0]);
    // Past the last d8 the pool is full again; the d6 stay as they were.
    press(&mut app, 'h');
    assert_eq!(app.hit_dice_used, [1, 0, 0, 0]);
}

#[test]
fn passive_senses_count_proficiency_and_expertise() {
    let mut app = biru();
    let passives = |app: &App| {
        let screen = draw(|f, area| super::sheet::core_stats::render(app, f, area));
        ["Perception:", "Insight:", "Investigation:"].map(|name| {
            let line = screen
                .lines()
                .find(|l| l.contains(&format!("Passive {name}")))
                .unwrap();
            let value = line.split(name).nth(1).unwrap().trim();
            value.split_whitespace().collect::<Vec<_>>().join(" ")
        })
    };
    assert_eq!(passives(&app), ["12", "12", "15"]);
    app.char_chosen_skills = vec!["Insight".into(), "Investigation".into()];
    assert_eq!(passives(&app), ["12", "15 (proficient)", "18 (proficient)"]);
    app.char_expertise_skills = vec!["Insight".into(), "Investigation".into()];
    assert_eq!(passives(&app), ["12", "18 (proficient)", "21 (proficient)"]);
}

fn with_intelligent_defense(app: &mut App) {
    let feature = json!({
        "id": 1, "name": "Intelligent Defense", "source_slug": "TacticianR20",
        "class_name": "Tactician", "level": 1, "is_subclass_gate": false,
        "entries": ["Intelligence may take the place of Dexterity in your Armor Class."],
    });
    app.char_class_sections = vec![adventure_sheet_core::ClassFeatureSection {
        class_name: "Tactician".into(),
        class_level: 3,
        features: vec![serde_json::from_value(feature).unwrap()],
        ..Default::default()
    }];
}

fn wear(app: &mut App, item_type: &str, ac: i32) {
    let character_id = uuid::Uuid::nil();
    app.all_items = vec![
        serde_json::from_value(json!({
            "id": 1, "name": "Armor", "source_id": 1, "source_slug": "XPHB", "type": item_type,
            "armor_class": {"ac": ac},
        }))
        .unwrap(),
    ];
    app.char_inventory = vec![
        serde_json::from_value(json!({
            "id": 1, "character_id": character_id, "item_id": 1, "quantity": 1,
            "is_equipped": true, "is_attuned": false,
        }))
        .unwrap(),
    ];
}

#[test]
fn intelligent_defense_puts_intelligence_into_ac() {
    let mut app = biru(); // Intelligence 20
    assert_eq!(app.calc_ac(3), 13);
    with_intelligent_defense(&mut app);
    assert_eq!(app.calc_ac(3), 15);
    // Only when it is better than Dexterity.
    assert_eq!(app.calc_ac(6), 16);

    wear(&mut app, "LA", 11);
    assert_eq!(app.calc_ac(3), 16);
    // Medium armor caps the modifier, heavy armor ignores it.
    wear(&mut app, "MA", 14);
    assert_eq!(app.calc_ac(1), 16);
    wear(&mut app, "HA", 16);
    assert_eq!(app.calc_ac(3), 16);
    wear(&mut app, "S", 2);
    assert_eq!(app.calc_ac(3), 17);
}

#[test]
fn raw_edit_opens_with_the_sum_of_the_class_levels() {
    let mut app = biru(); // Wizard 5 / Tactician 3 with 0 XP
    let character = app.active_character.clone().unwrap();
    app.init_edit_level(&character);
    assert_eq!(app.edit_buffers[2], "8");

    // Classes of another character do not count.
    let other = crate::models::character::Character {
        id: uuid::Uuid::from_u128(1),
        experience_pts: 900,
        ..Default::default()
    };
    app.init_edit_level(&other);
    assert_eq!(app.edit_buffers[2], "3");
}

#[test]
fn a_spell_from_an_invocation_names_it() {
    let mut app = biru();
    app.optional_features = vec![
        serde_json::from_value(json!({
            "id": 6, "name": "Armor of Shadows", "source_slug": "XPHB",
            "feature_type": "EI", "prerequisite": null, "entries": [],
        }))
        .unwrap(),
    ];
    let mut spell = CharacterSpell {
        source_type: "optional_feature".into(),
        source_class_id: Some(WIZARD),
        source_optional_feature_id: Some(6),
        ..Default::default()
    };
    assert_eq!(app.spell_source_label(&spell), "Armor of Shadows");
    // An option the compendium does not have: the class that took it.
    spell.source_optional_feature_id = Some(7);
    assert_eq!(app.spell_source_label(&spell), "Wizard");
}

#[test]
fn inventory_shows_the_weight_and_what_can_be_carried() {
    let mut app = biru();
    let character = app.active_character.as_mut().unwrap();
    character.strength = 15;
    character.size = Some("Medium".into());
    app.all_items = vec![
        serde_json::from_value(json!({
            "id": 900, "name": "Oil", "source_id": 1, "weight": "1.50"
        }))
        .unwrap(),
    ];
    app.char_inventory = vec![
        serde_json::from_value(json!({
            "id": 1, "character_id": uuid::Uuid::nil(), "item_id": 900, "quantity": 3,
            "is_equipped": false, "is_attuned": false, "notes": null,
        }))
        .unwrap(),
    ];
    let screen = draw(|f, area| super::sheet::inventory::render(&mut app, f, area));
    assert!(
        screen.contains("Carried 4.5 / 225 lb   Push/Drag/Lift 450 lb   Size Medium"),
        "{screen}"
    );
    assert!(screen.contains("4.5 lb"), "{screen}");
}

#[test]
fn features_show_the_temporary_hit_points_they_give() {
    let mut app = biru();
    app.active_character.as_mut().unwrap().charisma = 17;
    app.char_class_sections = vec![adventure_sheet_core::ClassFeatureSection {
        class_name: "Warlock".into(),
        class_level: 5,
        features: vec![
            serde_json::from_value(json!({
                "id": 1, "name": "Dark One's Blessing", "source_slug": "XPHB",
                "class_name": "Warlock", "level": 3, "is_subclass_gate": false,
                "entries": ["Beating an enemy is worth {@variantrule Temporary Hit Points|XPHB} equal to \
                    your Charisma modifier plus your Warlock level (minimum of 1 \
                    {@variantrule Temporary Hit Points|XPHB|point})."],
            }))
            .unwrap(),
        ],
        ..Default::default()
    }];
    for tab in [
        crate::app::ui_state::FeaturesSubTab::All,
        crate::app::ui_state::FeaturesSubTab::ClassFeatures,
    ] {
        app.features_sub_tab = tab;
        let screen = draw(|f, area| super::sheet::features::render(&mut app, f, area));
        assert!(screen.contains("8 temp HP"), "{screen}");
    }
}
