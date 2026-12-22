use ratatui::{Terminal, backend::TestBackend};
use serde_json::{Value, json};

use super::*;
use crate::app::ClassFeatureSection;
use crate::app::events::sheet::handle_sheet_key;
use crate::client::ApiClient;
use crate::models::actions::CharacterActionsResponse;
use crate::models::app_state::{Screen, SheetTab};
use crate::models::character::{Character, CharacterSpell};
use crate::models::compendium::ClassFeature;
use crossterm::event::{KeyCode, KeyEvent};

fn test_app() -> App {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();
    App::new(ApiClient::new(), rt.handle().clone())
}

fn spell(id: i32, name: &str, level: i32, unit: &str, text: &str) -> Spell {
    serde_json::from_value(json!({
        "id": id, "name": name, "source_id": 1, "level": level, "school": "V",
        "casting_time": [{"number": 1, "unit": unit}],
        "range": {"type": "point", "distance": {"type": "feet", "amount": 60}},
        "components": {"v": true, "s": true},
        "entries": [text],
        "classes": [{"name": "Wizard"}],
    }))
    .unwrap()
}

fn feature(name: &str, text: &str) -> ClassFeature {
    ClassFeature {
        id: 0,
        name: name.into(),
        source_slug: "XPHB".into(),
        class_name: "Wizard".into(),
        level: 1,
        entries: Some(vec![Value::String(text.into())]),
        is_subclass_gate: false,
    }
}

fn entry(name: &str, source: &str) -> ActionEntry {
    ActionEntry {
        name: name.into(),
        source: Some(source.into()),
        description: Some(format!("{name} rules from {source}")),
        range: None,
        hit_bonus: None,
        damage: None,
        max_uses: None,
        current_uses: None,
        reset_type: None,
        time: None,
    }
}

/// Wizard 5 with INT 20: spell attack +8, save DC 16.
fn wizard() -> App {
    let mut app = test_app();
    let mut fire_bolt = spell(
        1,
        "Fire Bolt",
        0,
        "action",
        "A ranged spell attack that burns for {@damage 1d10} Fire damage.",
    );
    fire_bolt.entries_higher_lvl = Some(json!([{"type": "entries", "name": "Cantrip Upgrade",
        "entries": ["Stronger at levels 5 ({@damage 2d10}), 11 ({@damage 3d10}), 17 ({@damage 4d10})."]}]));
    let mut detect_magic = spell(4, "Detect Magic", 1, "action", "You sense magic.");
    detect_magic.ritual = Some(true);
    detect_magic.concentration = Some(true);
    app.all_spells = vec![
        fire_bolt,
        spell(
            2,
            "Fireball",
            3,
            "action",
            "Creatures nearby roll a Dexterity saving throw or burn for {@damage 8d6} Fire damage.",
        ),
        spell(
            3,
            "Mage Armor",
            1,
            "action",
            "The target's base AC becomes 13.",
        ),
        detect_magic,
        spell(5, "Misty Step", 2, "bonus", "You teleport up to 30 feet."),
        spell(6, "Shield", 1, "reaction", "You have a +5 bonus to AC."),
        spell(7, "Mending", 0, "minute", "This spell repairs a break."),
        spell(
            8,
            "Ray of Sickness",
            1,
            "action",
            "Make a ranged spell attack. The target takes {@damage 2d8} Poison damage.",
        ),
    ];
    let character = Character {
        name: "Biru".into(),
        strength: 9,
        dexterity: 16,
        intelligence: 20,
        ..Default::default()
    };
    // Detect Magic and Ray of Sickness are in the spellbook but not prepared.
    app.char_spells = (1..=8)
        .map(|spell_id| CharacterSpell {
            character_id: character.id,
            spell_id,
            is_prepared: !matches!(spell_id, 4 | 8),
            ..Default::default()
        })
        .collect();
    app.active_character = Some(character);
    app.active_total_level = Some(5);
    app.active_proficiency_bonus = Some(3);
    app.char_class_name = "Wizard".into();
    app.char_class_sections = vec![ClassFeatureSection {
        class_name: "Wizard".into(),
        class_level: 5,
        features: vec![
            feature("Spellcasting", "You can cast spells as an action."),
            feature(
                "Arcane Recovery",
                "A {@variantrule Short Rest|XPHB} gives back some spell slots.\n\
                 Once you use this feature, you can't repeat it before a {@variantrule Long Rest|XPHB}.",
            ),
            feature("Scholar", "You have Expertise in the chosen skill."),
        ],
        ..Default::default()
    }];
    // What the backend sends: every edition of every action in the compendium.
    app.char_actions = Some(CharacterActionsResponse {
        all: vec![
            entry("Activate an Item", "DMG"),
            entry("Dash", "PHB"),
            entry("Dash", "XPHB"),
            entry("Disarm", "DMG"),
        ],
        attack: vec![],
        action: vec![],
        bonus_action: vec![],
        reaction: vec![],
        other: vec![],
        limited_use: vec![],
    });
    app.screen = Screen::CharacterSheet;
    app.sheet_tab = SheetTab::Actions;
    app.sidebar_focused = false;
    app
}

fn attacks(app: &App) -> Vec<AttackRow> {
    app.action_rows()
        .into_iter()
        .filter_map(|r| match r {
            ActionRow::Attack(a) => Some(a),
            _ => None,
        })
        .collect()
}

fn spell_names(app: &App, wanted: &str) -> Vec<String> {
    app.action_rows()
        .into_iter()
        .filter_map(|r| match r {
            ActionRow::Spells { title, spells } if title == wanted => Some(spells),
            _ => None,
        })
        .flatten()
        .map(|s| s.name)
        .collect()
}

fn features(app: &App) -> Vec<FeatureRow> {
    app.action_rows()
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
fn attack_table_lists_damaging_spells_and_unarmed_strike() {
    let app = wizard();
    let rows = attacks(&app);
    let names: Vec<&str> = rows.iter().map(|a| a.name.as_str()).collect();
    // No Mage Armor (no damage) and no Ray of Sickness (not prepared).
    assert_eq!(names, ["Fire Bolt", "Fireball", "Unarmed Strike"]);

    assert_eq!(rows[0].hit_dc, "+8");
    assert_eq!(rows[0].damage, "2d10 Fire", "cantrip dice at level 5");
    assert_eq!(rows[0].kind, "Cantrip • Wizard");
    assert_eq!(rows[0].range, "60 ft.");
    assert_eq!(rows[0].notes, "V/S");
    assert_eq!(rows[1].hit_dc, "DEX 16");
    assert_eq!(rows[1].damage, "8d6 Fire");
    // STR 9: +3 proficiency, -1 strength.
    assert_eq!(rows[2].hit_dc, "+2");
    assert_eq!(rows[2].damage, "0 Bludgeoning");
}

#[test]
fn spells_are_grouped_by_casting_time() {
    let mut app = wizard();
    // Detect Magic is not prepared, but a Wizard casts rituals from the book.
    assert_eq!(spell_names(&app, "Ritual Spells"), ["Detect Magic"]);
    app.actions_sub_tab = ActionsSubTab::BonusAction;
    assert_eq!(spell_names(&app, "Spells"), ["Misty Step"]);
    app.actions_sub_tab = ActionsSubTab::Reaction;
    assert_eq!(spell_names(&app, "Spells"), ["Shield"]);
    app.actions_sub_tab = ActionsSubTab::Other;
    assert_eq!(spell_names(&app, "Spells"), ["Mending"]);
}

#[test]
fn only_activatable_features_are_listed() {
    let app = wizard();
    let rows = features(&app);
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0].name, "Arcane Recovery");
    assert_eq!(rows[0].activation, Activation::Special);
    assert_eq!(
        rows[0].uses,
        Some(Uses {
            counter: "Arcane Recovery".into(),
            max: 1,
            current: 1,
            reset: "Long Rest".into(),
            die: None,
            on_server: false,
        })
    );
}

#[test]
fn activation_uses_the_first_action_mentioned() {
    let bonus = "As a {@variantrule Bonus Action|XPHB}, you can unleash magic.";
    assert_eq!(activation_in_text(bonus), Some(Activation::Bonus));
    assert_eq!(
        activation_in_text("You can take a {@variantrule Reaction|XPHB} to absorb damage."),
        Some(Activation::Reaction)
    );
    assert_eq!(
        activation_in_text("As a Magic action, present your Holy Symbol, or as a Bonus Action."),
        Some(Activation::Action)
    );
    assert_eq!(activation_in_text("You gain a skill."), None);
}

#[test]
fn spells_that_boost_other_attacks_are_not_attacks() {
    let enlarge = spell(
        9,
        "Enlarge/Reduce",
        2,
        "action",
        "An unwilling target rolls a Constitution saving throw. Its attacks deal an extra {@damage 1d4} damage.",
    );
    assert_eq!(spell_damage(&enlarge, 8), None);
}

#[test]
fn uses_are_read_from_the_feature_text() {
    let app = wizard();
    let uses = |text: &str| app.uses_in_text(text);
    assert_eq!(
        uses("You can use this feature twice before you need a Long Rest."),
        Some((2, "Long Rest".into()))
    );
    assert_eq!(
        uses(
            "This works a number of times equal to your Proficiency Bonus, refreshed by a Short or Long Rest."
        ),
        Some((3, "Short or Long Rest".into()))
    );
    assert_eq!(uses("You always have this spell prepared."), None);
}

#[test]
fn weapons_use_finesse_damage_dice_and_range() {
    let mut app = wizard();
    app.all_items = vec![
        serde_json::from_value(json!({
            "id": 1, "name": "Dagger", "source_id": 1, "type": "M|XPHB",
            "damage": {"dmg1": "1d4", "dmgType": "P"},
            "properties": ["F|XPHB", "L|XPHB", "T|XPHB"],
        }))
        .unwrap(),
    ];
    app.char_inventory = vec![
        serde_json::from_value(json!({
            "id": 1, "character_id": uuid::Uuid::nil(), "item_id": 1,
            "quantity": 1, "is_equipped": true, "is_attuned": false,
        }))
        .unwrap(),
    ];
    let rows = attacks(&app);
    assert_eq!(rows[0].name, "Dagger");
    assert_eq!(
        rows[0].hit_dc, "+6",
        "DEX 16 beats STR 9 on a finesse weapon"
    );
    assert_eq!(rows[0].damage, "1d4+3 Piercing");
    assert_eq!(rows[0].range, "5 ft. (20/60)");
    assert_eq!(rows[0].notes, "Finesse, Light, Thrown");
}

#[test]
fn extra_attack_raises_attacks_per_action() {
    let mut app = wizard();
    assert_eq!(app.attacks_per_action(), 1);
    app.char_class_sections[0]
        .features
        .push(feature("Extra Attack", "You can attack twice."));
    assert_eq!(app.attacks_per_action(), 2);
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
        .action_rows()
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

/// Shortened features of the homebrew class. Only the phrases the parser looks
/// for are worded as in the compendium.
const PERFECT_PLAN: &str = "Planning for ten minutes sets the number of Perfect Plan dice equal to your Intelligence modifier (minimum of 1), all of which are d4s.\n\
     When any creature rolls a d20 Test, you may use your Reaction to spend a die on it.\n\
     Dice are used one by one and are gone after the roll.\n\
     After planning you can't do so again until your next Long Rest, which also clears leftover dice.\n\
     From level 5, your maximum number of Perfect Plan dice is instead equal to your Intelligence modifier plus your Proficiency Bonus (minimum of 4).";
const CONTINGENCY_PLAN: &str = "After a Short Rest you may regain a number of expended Perfect Plan dice equal to half your maximum (rounded up).\n\
     You can't use it again until after a Long Rest.";
const ANALYZE: &str = "As a Bonus Action, you size up a creature. The extra Reaction this gives is reserved for Perfect Plan dice.";

/// Biru from the Roll20 PDF: Wizard 5 / Tactician 3, High Elf, Magic Initiate.
fn biru() -> App {
    let mut app = wizard();
    app.active_total_level = Some(8);
    app.char_class_sections.push(ClassFeatureSection {
        class_name: "Tactician".into(),
        class_level: 3,
        features: vec![
            feature("Analyze", ANALYZE),
            feature("Contingency Plan", CONTINGENCY_PLAN),
            feature("Perfect Plan", PERFECT_PLAN),
        ],
        ..Default::default()
    });

    let lineage = "That spell is always ready. Between rests, cast it once without a spell slot; a {@variantrule Long Rest|XPHB} restores this.";
    app.races = vec![
        serde_json::from_value(json!({
            "id": 1, "name": "Elf", "source_id": 1, "size": ["M"], "speed": 30,
            "ability_bonuses": [], "trait_tags": [],
            "entries": [{"type": "entries", "name": "Elven Lineage", "entries": [lineage, {
                "type": "table",
                "colLabels": ["Lineage", "Level 1", "Level 3", "Level 5"],
                "rows": [
                    ["Drow", "{@spell Dancing Lights|XPHB}", "{@spell Faerie Fire|XPHB}", "{@spell Darkness|XPHB}"],
                    ["High Elf", "{@spell Prestidigitation|XPHB}", "{@spell Detect Magic|XPHB}", "{@spell Misty Step|XPHB}"],
                ],
            }]}],
        }))
        .unwrap(),
    ];
    app.char_race_traits = vec![("Elven Lineage".into(), clean_5etools_markup(lineage))];
    app.char_subrace_name = "High Elf".into();
    app.all_feats = vec![
        serde_json::from_value(json!({
            "id": 7, "name": "Magic Initiate", "source_id": 1, "has_uses": true,
            "entries": ["Pick a level 1 spell. Between rests, cast it once without a spell slot; a Long Rest restores this."],
        }))
        .unwrap(),
    ];
    let character = app.active_character.as_mut().unwrap();
    character.id = uuid::Uuid::new_v4();
    character.race_id = Some(1);
    app.char_feats = vec![
        serde_json::from_value(json!({
            "id": 1, "character_id": character.id, "feat_id": 7,
        }))
        .unwrap(),
    ];
    app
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
        .action_rows()
        .iter()
        .filter(|r| r.is_selectable())
        .position(|r| matches!(r, ActionRow::Feature(f) if f.name == name))
        .unwrap();
    app.actions_list_state.select(Some(index));
    handle_sheet_key(app, KeyEvent::from(KeyCode::Char(key)));
}

#[test]
fn limited_uses_match_the_roll20_sheet() {
    let mut app = biru();
    app.actions_sub_tab = ActionsSubTab::LimitedUse;
    let uses: Vec<(String, i32, String)> = features(&app)
        .into_iter()
        .map(|f| (f.name, f.uses.as_ref().unwrap().max, f.uses.unwrap().reset))
        .collect();
    let expected = [
        ("Arcane Recovery", 1),
        ("Contingency Plan", 1),
        ("Perfect Plan", 5),
        ("Detect Magic (High Elf)", 1),
        ("Misty Step (High Elf)", 1),
        ("Magic Initiate", 1),
    ]
    .map(|(name, max)| (name.to_string(), max, "Long Rest".to_string()));
    assert_eq!(uses, expected);
    assert_eq!(
        find(&app, "Perfect Plan").uses.unwrap().die.as_deref(),
        Some("d4")
    );
}

#[test]
fn free_casts_stay_out_of_the_other_groups() {
    let app = biru();
    assert!(
        features(&app)
            .iter()
            .all(|f| f.activation != Activation::FreeCast)
    );
}

#[test]
fn perfect_plan_dice_grow_with_the_tactician_level() {
    let mut app = biru();
    // Character level 8, but Tactician 3: still only the INT modifier.
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().max, 5);
    app.char_class_sections[1].class_level = 5;
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().max, 8);
    app.active_character.as_mut().unwrap().intelligence = 8;
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().max, 4, "minimum");
    app.char_class_sections[1].class_level = 3;
    assert_eq!(find(&app, "Perfect Plan").uses.unwrap().max, 1, "minimum");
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

#[test]
fn eldritch_blast_shows_its_beams_and_agonizing_blast() {
    let mut app = wizard();
    let mut blast = spell(
        9,
        "Eldritch Blast",
        0,
        "action",
        "A ranged spell attack that strikes for {@damage 1d10} Force damage.",
    );
    blast.entries_higher_lvl = Some(json!([{"type": "entries", "name": "Cantrip Upgrade",
        "entries": ["Fires two beams at level 5, then three beams at level 11, then four beams at level 17."]}]));
    let damage = |app: &App, level| app.cantrip_bonus(&blast, spell_damage(&blast, level).unwrap());
    assert_eq!(damage(&app, 5), "2x 1d10 Force");

    app.active_character.as_mut().unwrap().charisma = 17;
    let invocation = feature("Invocation: Agonizing Blast", "Add your Charisma modifier.");
    app.char_class_sections[0].features.push(invocation);
    assert_eq!(damage(&app, 5), "2x 1d10+3 Force");
    app.active_total_level = Some(4);
    assert_eq!(damage(&app, 4), "1d10+3 Force");

    // Other cantrips stay as they are.
    let fire_bolt = app.all_spells[0].clone();
    assert_eq!(
        app.cantrip_bonus(&fire_bolt, "1d10 Fire".into()),
        "1d10 Fire"
    );
}

#[test]
fn granted_spells_come_from_the_book_that_is_named() {
    let mut old = spell(20, "Command", 1, "action", "");
    old.source_slug = "PHB".into();
    let mut new = spell(21, "Command", 1, "action", "");
    new.source_slug = "XPHB".into();
    let granted = |raw: &str| {
        let mut out = Vec::new();
        App::collect_additional_spells(
            &json!([{"prepared": {"3": [raw]}}]),
            3,
            &[old.clone(), new.clone()],
            "Fiend",
            &mut out,
        );
        out[0].0
    };
    assert_eq!(granted("command|xphb"), 21);
    assert_eq!(granted("command"), 20);
}

#[test]
fn older_cantrips_scale_from_their_main_text() {
    let bonfire = spell(
        9,
        "Create Bonfire",
        0,
        "action",
        "A failed Dexterity saving throw means {@damage 1d8} fire damage. It grows by \
         {@damage 1d8} at 5th level ({@damage 2d8}) and 11th level ({@damage 3d8}).",
    );
    let both = |level| {
        let effect = crate::utils::spell_info::spell_effect(&bonfire, level);
        (spell_damage(&bonfire, level).unwrap(), effect.unwrap())
    };
    assert_eq!(both(4), ("1d8 Fire".into(), "1d8 fire".into()));
    assert_eq!(both(5), ("2d8 Fire".into(), "2d8 fire".into()));
    assert_eq!(both(11), ("3d8 Fire".into(), "3d8 fire".into()));
}
