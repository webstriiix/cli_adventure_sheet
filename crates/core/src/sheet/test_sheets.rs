//! Made-up characters for tests, here and in the apps that use this library.

use serde_json::{Value, json};

use crate::client::ApiClient;
use crate::models::actions::{ActionEntry, CharacterActionsResponse};
use crate::models::character::{Character, CharacterSpell};
use crate::models::compendium::{ClassFeature, Spell};
use crate::utils::clean_5etools_markup;
use crate::{ClassFeatureSection, Core};

fn empty() -> Core {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _guard = rt.enter();
    Core::new(ApiClient::new(), rt.handle().clone())
}

/// A spell with V/S components and a range of 60 feet.
pub fn spell(id: i32, name: &str, level: i32, unit: &str, text: &str) -> Spell {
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

/// A level 1 Wizard feature.
pub fn feature(name: &str, text: &str) -> ClassFeature {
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

/// An action as the backend lists it.
pub fn entry(name: &str, source: &str) -> ActionEntry {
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
pub fn wizard() -> Core {
    let mut core = empty();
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
    core.all_spells = vec![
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
    core.char_spells = (1..=8)
        .map(|spell_id| CharacterSpell {
            character_id: character.id,
            spell_id,
            is_prepared: !matches!(spell_id, 4 | 8),
            ..Default::default()
        })
        .collect();
    core.active_character = Some(character);
    core.active_total_level = Some(5);
    core.active_proficiency_bonus = Some(3);
    core.char_class_name = "Wizard".into();
    core.char_class_sections = vec![ClassFeatureSection {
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
    core.char_actions = Some(CharacterActionsResponse {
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
    core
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
pub fn biru() -> Core {
    let mut core = wizard();
    core.active_total_level = Some(8);
    core.char_class_sections.push(ClassFeatureSection {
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
    core.races = vec![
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
    core.char_race_traits = vec![("Elven Lineage".into(), clean_5etools_markup(lineage))];
    core.char_subrace_name = "High Elf".into();
    core.all_feats = vec![
        serde_json::from_value(json!({
            "id": 7, "name": "Magic Initiate", "source_id": 1, "has_uses": true,
            "entries": ["Pick a level 1 spell. Between rests, cast it once without a spell slot; a Long Rest restores this."],
        }))
        .unwrap(),
    ];
    let character = core.active_character.as_mut().unwrap();
    character.id = uuid::Uuid::new_v4();
    character.race_id = Some(1);
    core.char_feats = vec![
        serde_json::from_value(json!({
            "id": 1, "character_id": character.id, "feat_id": 7,
        }))
        .unwrap(),
    ];
    core
}
