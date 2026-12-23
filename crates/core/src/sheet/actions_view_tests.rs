use serde_json::json;

use super::*;
use crate::sheet::test_sheets::{biru, feature, spell, wizard};

fn features_on(core: &Core, tab: ActionsSubTab) -> Vec<FeatureRow> {
    core.action_rows(tab)
        .into_iter()
        .filter_map(|r| match r {
            ActionRow::Feature(f) => Some(f),
            _ => None,
        })
        .collect()
}

fn features(core: &Core) -> Vec<FeatureRow> {
    features_on(core, ActionsSubTab::All)
}

fn find(core: &Core, name: &str) -> FeatureRow {
    features(core)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("{name} is not listed"))
}

fn attacks(core: &Core) -> Vec<AttackRow> {
    core.action_rows(ActionsSubTab::All)
        .into_iter()
        .filter_map(|r| match r {
            ActionRow::Attack(a) => Some(a),
            _ => None,
        })
        .collect()
}

fn spell_names(core: &Core, tab: ActionsSubTab, wanted: &str) -> Vec<String> {
    core.action_rows(tab)
        .into_iter()
        .filter_map(|r| match r {
            ActionRow::Spells { title, spells } if title == wanted => Some(spells),
            _ => None,
        })
        .flatten()
        .map(|s| s.name)
        .collect()
}

#[test]
fn attack_table_lists_damaging_spells_and_unarmed_strike() {
    let core = wizard();
    let rows = attacks(&core);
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
    let core = wizard();
    // Detect Magic is not prepared, but a Wizard casts rituals from the book.
    assert_eq!(
        spell_names(&core, ActionsSubTab::All, "Ritual Spells"),
        ["Detect Magic"]
    );
    assert_eq!(
        spell_names(&core, ActionsSubTab::BonusAction, "Spells"),
        ["Misty Step"]
    );
    assert_eq!(
        spell_names(&core, ActionsSubTab::Reaction, "Spells"),
        ["Shield"]
    );
    assert_eq!(
        spell_names(&core, ActionsSubTab::Other, "Spells"),
        ["Mending"]
    );
}

#[test]
fn only_activatable_features_are_listed() {
    let core = wizard();
    let rows = features(&core);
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
    let core = wizard();
    let uses = |text: &str| core.uses_in_text(text);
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
    let mut core = wizard();
    core.all_items = vec![
        serde_json::from_value(json!({
            "id": 1, "name": "Dagger", "source_id": 1, "type": "M|XPHB",
            "damage": {"dmg1": "1d4", "dmgType": "P"},
            "properties": ["F|XPHB", "L|XPHB", "T|XPHB"],
        }))
        .unwrap(),
    ];
    core.char_inventory = vec![
        serde_json::from_value(json!({
            "id": 1, "character_id": uuid::Uuid::nil(), "item_id": 1,
            "quantity": 1, "is_equipped": true, "is_attuned": false,
        }))
        .unwrap(),
    ];
    let rows = attacks(&core);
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
    let mut core = wizard();
    assert_eq!(core.attacks_per_action(), 1);
    core.char_class_sections[0]
        .features
        .push(feature("Extra Attack", "You can attack twice."));
    assert_eq!(core.attacks_per_action(), 2);
}

#[test]
fn limited_uses_match_the_roll20_sheet() {
    let core = biru();
    let uses: Vec<(String, i32, String)> = features_on(&core, ActionsSubTab::LimitedUse)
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
        find(&core, "Perfect Plan").uses.unwrap().die.as_deref(),
        Some("d4")
    );
}

#[test]
fn free_casts_stay_out_of_the_other_groups() {
    let core = biru();
    assert!(
        features(&core)
            .iter()
            .all(|f| f.activation != Activation::FreeCast)
    );
}

#[test]
fn perfect_plan_dice_grow_with_the_tactician_level() {
    let mut core = biru();
    // Character level 8, but Tactician 3: still only the INT modifier.
    assert_eq!(find(&core, "Perfect Plan").uses.unwrap().max, 5);
    core.char_class_sections[1].class_level = 5;
    assert_eq!(find(&core, "Perfect Plan").uses.unwrap().max, 8);
    core.active_character.as_mut().unwrap().intelligence = 8;
    assert_eq!(find(&core, "Perfect Plan").uses.unwrap().max, 4, "minimum");
    core.char_class_sections[1].class_level = 3;
    assert_eq!(find(&core, "Perfect Plan").uses.unwrap().max, 1, "minimum");
}

#[test]
fn eldritch_blast_shows_its_beams_and_agonizing_blast() {
    let mut core = wizard();
    let mut blast = spell(
        9,
        "Eldritch Blast",
        0,
        "action",
        "A ranged spell attack that strikes for {@damage 1d10} Force damage.",
    );
    blast.entries_higher_lvl = Some(json!([{"type": "entries", "name": "Cantrip Upgrade",
        "entries": ["Fires two beams at level 5, then three beams at level 11, then four beams at level 17."]}]));
    let damage =
        |core: &Core, level| core.cantrip_bonus(&blast, spell_damage(&blast, level).unwrap());
    assert_eq!(damage(&core, 5), "2x 1d10 Force");

    core.active_character.as_mut().unwrap().charisma = 17;
    let invocation = feature("Invocation: Agonizing Blast", "Add your Charisma modifier.");
    core.char_class_sections[0].features.push(invocation);
    assert_eq!(damage(&core, 5), "2x 1d10+3 Force");
    core.active_total_level = Some(4);
    assert_eq!(damage(&core, 4), "1d10+3 Force");

    // Other cantrips stay as they are.
    let fire_bolt = core.all_spells[0].clone();
    assert_eq!(
        core.cantrip_bonus(&fire_bolt, "1d10 Fire".into()),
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
        Core::collect_additional_spells(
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
