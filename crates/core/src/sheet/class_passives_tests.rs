//! Class passives, checked against the wording of the 5etools entries.

use serde_json::json;

use crate::ClassFeatureSection;
use crate::Core;
use crate::client::ApiClient;
use crate::models::character::{Character, CharacterClass};

const SHIELD: (&str, &str, i32) = ("Shield", "S", 2);
const LEATHER: (&str, &str, i32) = ("Leather Armor", "LA", 11);
const PLATE: (&str, &str, i32) = ("Plate Armor", "HA", 18);

/// STR +1, DEX +2, CON +3, INT +0, WIS +4, CHA +5, with a +3 proficiency bonus.
fn hero() -> Core {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let mut core = Core::new(ApiClient::new(), rt.handle().clone());
    core.active_character = Some(Character {
        strength: 12,
        dexterity: 14,
        constitution: 16,
        intelligence: 10,
        wisdom: 18,
        charisma: 20,
        ..Default::default()
    });
    core.active_total_level = Some(5);
    core.active_proficiency_bonus = Some(3);
    core
}

fn with(class: &str, level: i32, features: &[(&str, &str)]) -> Core {
    let mut core = hero();
    add_class(&mut core, class, level, features);
    core
}

fn add_class(core: &mut Core, class: &str, level: i32, features: &[(&str, &str)]) {
    let features = features
        .iter()
        .map(|(name, text)| {
            serde_json::from_value(json!({
                "id": 1, "name": name, "source_slug": "XPHB", "class_name": class,
                "level": 1, "is_subclass_gate": false, "entries": [text],
            }))
            .unwrap()
        })
        .collect();
    core.char_class_sections.push(ClassFeatureSection {
        class_name: class.into(),
        class_level: level,
        features,
        ..Default::default()
    });
}

fn equip(core: &mut Core, items: &[(&str, &str, i32)]) {
    let ids = 1..;
    core.all_items = ids
        .clone()
        .zip(items)
        .map(|(id, (name, kind, ac)): (i32, _)| {
            serde_json::from_value(json!({
                "id": id, "name": name, "source_id": 1, "type": kind, "armor_class": ac,
                "damage": {"dmg1": "1d6", "dmgType": "B"},
            }))
            .unwrap()
        })
        .collect();
    core.char_inventory = ids
        .zip(items)
        .map(|(id, _): (i32, _)| {
            serde_json::from_value(json!({
                "id": id, "character_id": uuid::Uuid::nil(), "item_id": id, "quantity": 1,
                "is_equipped": true, "is_attuned": false,
            }))
            .unwrap()
        })
        .collect();
}

fn take_feat(core: &mut Core, name: &str, source: &str) {
    core.all_feats = vec![
        serde_json::from_value(json!({
            "id": 1, "name": name, "source_id": 1, "source_slug": source,
            "prerequisite": null, "ability": null, "entries": [], "has_uses": false,
        }))
        .unwrap(),
    ];
    core.char_feats = vec![
        serde_json::from_value(json!({
            "id": 1, "character_id": uuid::Uuid::nil(), "feat_id": 1, "uses_remaining": null,
        }))
        .unwrap(),
    ];
}

fn class_levels(core: &mut Core, levels: &[(&str, i32, bool)]) {
    core.char_classes = levels
        .iter()
        .enumerate()
        .map(|(i, (_, level, primary))| CharacterClass {
            id: i as i32 + 1,
            character_id: uuid::Uuid::nil(),
            class_id: i as i32 + 1,
            level: *level,
            is_primary: *primary,
            subclass_id: None,
        })
        .collect();
}

fn lay_on_hands_max(core: &Core) -> i32 {
    core.derive_actions()
        .into_iter()
        .find(|a| a.name == "Lay on Hands")
        .unwrap()
        .max_uses
        .unwrap()
}

#[test]
fn lay_on_hands_counts_the_paladin_level_only() {
    let mut core = hero();
    core.active_total_level = Some(6);
    core.char_class_name = "Paladin".into();
    class_levels(&mut core, &[("Paladin", 4, true), ("Barbarian", 2, false)]);
    assert_eq!(lay_on_hands_max(&core), 20);

    // A pool the server sent for a total level does not change it.
    core.char_resources = Some(
        serde_json::from_value(json!({
            "class_name": "Paladin", "source": "PHB", "level": 6,
            "lay_on_hands_pool": 30, "channel_divinity_uses": null,
            "subclass_options": null,
        }))
        .unwrap(),
    );
    assert_eq!(lay_on_hands_max(&core), 20);
}

#[test]
fn a_single_class_paladin_keeps_the_full_pool() {
    let mut core = hero();
    core.active_total_level = Some(6);
    core.char_class_name = "Paladin".into();
    class_levels(&mut core, &[("Paladin", 6, true)]);
    assert_eq!(lay_on_hands_max(&core), 30);
}

fn attack(core: &Core, name: &str) -> (String, String) {
    let entry = core
        .derive_actions()
        .into_iter()
        .find(|a| a.name == name)
        .unwrap();
    (entry.hit_bonus.unwrap(), entry.damage.unwrap())
}

#[test]
fn barbarian_adds_constitution_to_ac_and_keeps_the_shield() {
    let mut core = with("Barbarian", 1, &[("Unarmored Defense", "")]);
    assert_eq!(core.calc_ac(2), 15);
    equip(&mut core, &[SHIELD]);
    assert_eq!(core.calc_ac(2), 17);
    equip(&mut core, &[LEATHER]);
    assert_eq!(core.calc_ac(2), 13);
}

#[test]
fn monk_and_dance_bard_lose_unarmored_defense_with_a_shield() {
    for (class, ac) in [("Monk", 16), ("Bard", 17)] {
        let mut core = with(class, 3, &[("Unarmored Defense", "")]);
        assert_eq!(core.calc_ac(2), ac, "{class}");
        equip(&mut core, &[SHIELD]);
        assert_eq!(core.calc_ac(2), 14, "{class}");
    }
}

#[test]
fn draconic_resilience_differs_per_edition() {
    let old = "Without armor, your AC becomes 13 + your Dexterity modifier.";
    let new = "Without armor, your base {@variantrule Armor Class|XPHB} is 10 plus both the Dexterity and the Charisma modifier.";
    let feature = "Draconic Resilience";
    assert_eq!(with("Sorcerer", 3, &[(feature, old)]).calc_ac(2), 15);
    assert_eq!(with("Sorcerer", 3, &[(feature, new)]).calc_ac(2), 17);
}

#[test]
fn unarmored_formulas_do_not_add_up() {
    let mut core = with("Barbarian", 1, &[("Unarmored Defense", "")]);
    add_class(&mut core, "Monk", 1, &[("Unarmored Defense", "")]);
    assert_eq!(core.calc_ac(2), 16);
    // The Monk's formula drops out with a shield, the Barbarian's stays.
    equip(&mut core, &[SHIELD]);
    assert_eq!(core.calc_ac(2), 17);
}

#[test]
fn intelligent_defense_also_works_inside_unarmored_defense() {
    let mut core = with("Barbarian", 1, &[("Unarmored Defense", "")]);
    add_class(&mut core, "Tactician", 1, &[("Intelligent Defense", "")]);
    core.active_character.as_mut().unwrap().intelligence = 18;
    assert_eq!(core.calc_ac(2), 17);
}

#[test]
fn defense_style_needs_armor() {
    let mut core = hero();
    take_feat(&mut core, "Defense", "XPHB");
    equip(&mut core, &[SHIELD]);
    assert_eq!(core.calc_ac(2), 14);
    equip(&mut core, &[PLATE, SHIELD]);
    assert_eq!(core.calc_ac(2), 21);
}

#[test]
fn speed_follows_class_level_and_armor() {
    let mut core = with("Barbarian", 5, &[("Fast Movement", "")]);
    assert_eq!(core.speed(), 40);
    equip(&mut core, &[LEATHER]);
    assert_eq!(core.speed(), 40);
    equip(&mut core, &[PLATE]);
    assert_eq!(core.speed(), 30);

    for (level, speed) in [(2, 40), (6, 45), (10, 50), (14, 55), (18, 60)] {
        let mut core = with("Monk", level, &[("Unarmored Movement", "")]);
        assert_eq!(core.speed(), speed, "level {level}");
        equip(&mut core, &[SHIELD]);
        assert_eq!(core.speed(), 30);
    }

    let tashas = "Your walking speed goes up by 5. You also learn to climb.";
    assert_eq!(with("Ranger", 6, &[("Roving", tashas)]).speed(), 35);
    let new = "Your Speed goes up by 10 feet unless you have Heavy armor on.";
    assert_eq!(with("Ranger", 6, &[("Roving", new)]).speed(), 40);
}

#[test]
fn initiative_collects_bonuses_and_advantage() {
    let init = |core: &Core| {
        let i = core.initiative();
        (i.modifier, i.advantage)
    };
    assert_eq!(init(&hero()), (2, false));
    assert_eq!(
        init(&with("Barbarian", 7, &[("Feral Instinct", "")])),
        (2, true)
    );
    assert_eq!(
        init(&with("Ranger", 3, &[("Dread Ambusher", "")])),
        (6, false)
    );

    let old = "attacks against creatures still waiting for their first turn have advantage";
    let new = "You have {@variantrule Advantage|XPHB} on {@variantrule Initiative|XPHB} rolls.";
    assert_eq!(init(&with("Rogue", 3, &[("Assassinate", old)])), (2, false));
    assert_eq!(init(&with("Rogue", 3, &[("Assassinate", new)])), (2, true));

    let mut core = hero();
    take_feat(&mut core, "Alert", "XPHB");
    assert_eq!(init(&core), (5, false));
    take_feat(&mut core, "Alert", "PHB");
    assert_eq!(init(&core), (7, false));
}

#[test]
fn jack_of_all_trades_fills_in_untrained_skills_only() {
    let new = "Checks for which you have no skill proficiency get half your {@variantrule Proficiency|XPHB|Proficiency Bonus} (round down).";
    let old =
        "ability checks that leave the bonus out get half your proficiency bonus, rounded down.";
    let mut core = with("Bard", 2, &[("Jack of All Trades", new)]);
    core.char_chosen_skills = vec!["Stealth".into()];
    let c = core.active_character.clone().unwrap();
    assert_eq!(core.skill_check(&c, "Acrobatics", "DEX"), (false, false, 3));
    assert_eq!(core.skill_check(&c, "Stealth", "DEX"), (true, false, 5));
    // Only the 2014 wording covers initiative, which uses no skill.
    assert_eq!(core.initiative().modifier, 2);
    let core = with("Bard", 2, &[("Jack of All Trades", old)]);
    assert_eq!(core.initiative().modifier, 3);
}

#[test]
fn remarkable_athlete_2014_rounds_up_for_physical_checks() {
    let old =
        "Strength, Dexterity and Constitution checks get half your proficiency bonus (round up)";
    let core = with("Fighter", 7, &[("Remarkable Athlete", old)]);
    let c = core.active_character.clone().unwrap();
    assert_eq!(core.skill_check(&c, "Athletics", "STR").2, 3);
    assert_eq!(core.skill_check(&c, "Arcana", "INT").2, 0);
    assert_eq!(core.initiative().modifier, 4);
}

#[test]
fn features_grant_save_proficiencies() {
    let trained = |core: &Core| {
        let c = core.active_character.clone().unwrap();
        ["STR", "DEX", "CON", "INT", "WIS", "CHA"].map(|a| core.saving_throw(&c, a).0)
    };
    assert_eq!(trained(&hero()), [false; 6]);
    let monk = with("Monk", 14, &[("Disciplined Survivor", "")]);
    assert_eq!(trained(&monk), [true; 6]);
    let old = "You gain proficiency in Wisdom saving throws.";
    let new = "Your Wisdom and Charisma saving throws are now proficient.";
    let rogue = |text| trained(&with("Rogue", 15, &[("Slippery Mind", text)]));
    assert_eq!(rogue(old), [false, false, false, false, true, false]);
    assert_eq!(rogue(new), [false, false, false, false, true, true]);
}

#[test]
fn aura_of_protection_adds_charisma_until_incapacitated() {
    let mut core = with("Paladin", 6, &[("Aura of Protection", "")]);
    let c = core.active_character.clone().unwrap();
    assert_eq!(core.saving_throw(&c, "STR").2, 6);
    core.conditions = vec!["Stunned".into()];
    assert_eq!(core.saving_throw(&c, "STR").2, 1);
    // The bonus is never below +1.
    core.conditions.clear();
    let shy = Character { charisma: 8, ..c };
    assert_eq!(core.saving_throw(&shy, "STR").2, 2);
}

#[test]
fn martial_arts_change_unarmed_strikes_and_monk_weapons() {
    let staff = ("Quarterstaff", "M", 0);
    let old = "A {@dice d4} can replace the usual damage die.";
    let mut core = with("Monk", 5, &[("Martial Arts", "")]);
    equip(&mut core, &[staff, ("Greatclub", "M", 0)]);
    let pair = |hit: &str, damage: &str| (hit.to_string(), damage.to_string());
    assert_eq!(
        attack(&core, "Unarmed Strike"),
        pair("+5", "1d8+2 Bludgeoning")
    );
    assert_eq!(
        attack(&core, "Quarterstaff"),
        pair("+5", "1d8+2 Bludgeoning")
    );
    assert_eq!(attack(&core, "Greatclub"), pair("+4", "1d6+1 Bludgeoning"));

    equip(&mut core, &[staff, SHIELD]);
    assert_eq!(attack(&core, "Unarmed Strike"), pair("+4", "2 Bludgeoning"));
    assert_eq!(
        attack(&core, "Quarterstaff"),
        pair("+4", "1d6+1 Bludgeoning")
    );

    let mut core = with("Monk", 1, &[("Martial Arts", old)]);
    equip(&mut core, &[staff]);
    assert_eq!(
        attack(&core, "Unarmed Strike"),
        pair("+5", "1d4+2 Bludgeoning")
    );
    // The weapon's own die stays when it is bigger.
    assert_eq!(
        attack(&core, "Quarterstaff"),
        pair("+5", "1d6+2 Bludgeoning")
    );
}

#[test]
fn archery_adds_two_to_ranged_attacks() {
    let mut core = hero();
    take_feat(&mut core, "Archery", "XPHB");
    equip(&mut core, &[("Longbow", "R", 0), ("Mace", "M", 0)]);
    assert_eq!(attack(&core, "Longbow").0, "+7");
    assert_eq!(attack(&core, "Mace").0, "+4");
}

#[test]
fn dueling_adds_two_to_damage_with_one_melee_weapon() {
    let mut core = hero();
    take_feat(&mut core, "Dueling", "XPHB");
    equip(&mut core, &[("Mace", "M", 0)]);
    let (hit, damage) = attack(&core, "Mace");
    assert_eq!(hit, "+4");
    assert_eq!(damage, "1d6+3 Bludgeoning");
}

#[test]
fn dueling_still_applies_with_a_shield() {
    let mut core = hero();
    take_feat(&mut core, "Dueling", "XPHB");
    equip(&mut core, &[("Mace", "M", 0), SHIELD]);
    let (hit, damage) = attack(&core, "Mace");
    assert_eq!(hit, "+4");
    assert_eq!(damage, "1d6+3 Bludgeoning");
}

#[test]
fn dueling_needs_exactly_one_melee_weapon() {
    let mace = ("Mace", "M", 0);
    let dagger = ("Dagger", "M", 0);
    let bow = ("Shortbow", "R", 0);
    for pair in [[mace, dagger], [mace, bow]] {
        let mut core = hero();
        take_feat(&mut core, "Dueling", "XPHB");
        equip(&mut core, &pair);
        assert_eq!(attack(&core, "Mace").1, "1d6+1 Bludgeoning");
    }
    let mut core = hero();
    take_feat(&mut core, "Dueling", "XPHB");
    equip(&mut core, &[bow]);
    assert_eq!(attack(&core, "Shortbow").1, "1d6+2 Bludgeoning");
}

#[test]
fn dueling_skips_two_handed_but_not_versatile() {
    let mut core = hero();
    take_feat(&mut core, "Dueling", "XPHB");
    equip(&mut core, &[("Greatsword", "M", 0)]);
    core.all_items[0].properties = Some(vec!["2H|XPHB".into()]);
    assert_eq!(attack(&core, "Greatsword").1, "1d6+1 Bludgeoning");

    let mut core = hero();
    take_feat(&mut core, "Dueling", "XPHB");
    equip(&mut core, &[("Quarterstaff", "M", 0)]);
    core.all_items[0].properties = Some(vec!["V|XPHB".into()]);
    assert_eq!(attack(&core, "Quarterstaff").1, "1d6+3 Bludgeoning");
}

#[test]
fn dueling_does_nothing_without_the_feat() {
    let mut core = hero();
    equip(&mut core, &[("Mace", "M", 0)]);
    assert_eq!(attack(&core, "Mace").1, "1d6+1 Bludgeoning");
}
