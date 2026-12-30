use std::io::Read;

use serde_json::json;

use super::content::{Attack, SpellLine};
use crate::Core;
use crate::sheet::test_sheets::{biru, feature, wizard};

/// The text of every page, a line for each piece.
fn pages(core: &Core) -> Vec<String> {
    let bytes = core.character_pdf().unwrap().bytes;
    let find = |from: usize, what: &[u8]| {
        let mut places = bytes[from..].windows(what.len());
        places.position(|w| w == what).map(|at| from + at)
    };
    let mut pages = Vec::new();
    let mut at = 0;
    while let Some(start) = find(at, b"\nstream\n") {
        let end = find(start, b"\nendstream").unwrap();
        let mut content = Vec::new();
        flate2::read::ZlibDecoder::new(&bytes[start + 8..end])
            .read_to_end(&mut content)
            .unwrap();
        let content: String = content.iter().map(|b| *b as char).collect();
        let shown = content.lines().filter_map(|l| l.strip_suffix(" Tj"));
        pages.push(shown.map(|l| format!("{}\n", plain(l))).collect());
        at = end + 10;
    }
    pages
}

/// Text with a bullet is written as "<2a95>" and not as "(...)".
fn plain(shown: &str) -> String {
    let Some(hex) = shown.strip_prefix('<') else {
        return shown.into();
    };
    let digits: Vec<char> = hex.trim_end_matches('>').chars().collect();
    digits
        .chunks(2)
        .map(|pair| pair.iter().fold(0, |n, d| n * 16 + d.to_digit(16).unwrap()))
        .filter_map(char::from_u32)
        .collect()
}

#[test]
fn exhaustion_does_not_change_the_printed_sheet() {
    for source in ["PHB", "XPHB"] {
        // The fixture has no classes: this Wizard is the primary class of the sheet.
        let mut core = wizard();
        core.classes = vec![
            serde_json::from_value(json!({
                "id": 1, "name": "Wizard", "source_slug": source, "hit_die": 6,
                "skill_choices": null, "starting_equipment": null,
            }))
            .unwrap(),
        ];
        core.active_class_id = 1;
        core.active_character = Some(crate::models::character::Character::default());
        assert_eq!(core.sheet_uses_2024_rules(), source == "XPHB", "{source}");
        let before = pages(&core);
        let speed_before = core.speed_lines();
        core.exhaustion = 3;
        core.conditions = vec!["Exhaustion".into()];
        assert_eq!(pages(&core), before, "{source}");
        assert_eq!(core.speed_lines(), speed_before, "{source}");
    }
}

#[test]
fn a_wizard_gets_five_pages() {
    let core = wizard();
    assert_eq!(
        core.character_pdf().unwrap().name,
        "Biru (Character Sheet).pdf"
    );
    let pages = pages(&core);
    assert_eq!(pages.len(), 5);
    for (page, title) in pages.iter().zip([
        "WEAPON ATTACKS & CANTRIPS",
        "(EQUIPMENT)",
        "ADDITIONAL EQUIPMENT",
        "CHARACTER BACKSTORY",
        "SPELL SAVE DC",
    ]) {
        assert!(page.contains(title), "{title}: {page}");
    }
    assert!(pages[0].contains("(Wizard 5)") && pages[0].contains("Fire Bolt"));
    assert!(pages[1].contains("Arcane Recovery"));
    assert!(pages[4].contains("(DEX 16)"));
}

#[test]
fn without_spells_there_is_no_page_for_them() {
    let mut core = wizard();
    core.char_spells.clear();
    core.char_caster_progression.clear();
    assert_eq!(pages(&core).len(), 4);
    core.active_character = None;
    assert!(core.character_pdf().is_none());
}

#[test]
fn nothing_long_gets_lost() {
    let mut core = biru();
    core.char_class_sections[0].features = (0..80)
        .map(|i| feature(&format!("Feature{i}."), &"A sentence of rules. ".repeat(12)))
        .collect();
    let story = "Once upon a time. ".repeat(400);
    core.active_character.as_mut().unwrap().notes = Some(format!(
        "Age: 34\nBackstory: {story} The end.\nPlayer: Someone"
    ));
    let pages = pages(&core);
    assert!(pages.len() > 5);
    let after_first = pages[1..].concat();
    for i in 0..80 {
        assert!(after_first.contains(&format!("Feature{i}.")), "{i}");
    }
    let all = pages.concat();
    assert!(all.contains("The end.") && all.contains("(34)"));
    assert!(pages[0].contains("(Someone)"));
}

#[test]
fn what_always_applies_is_read_from_the_features() {
    let mut core = wizard();
    core.char_race_traits = [
        ("Sight", "You have Darkvision with a range of 60 feet."),
        (
            "Tough",
            "You have Resistance to Poison damage. You also have Advantage on saving throws against poison.",
        ),
        (
            "Fury",
            "As a Bonus Action, you get angry.\nYou have Resistance to Fire damage.",
        ),
    ]
    .map(|(name, text)| (name.to_string(), text.to_string()))
    .to_vec();
    let standing = core.standing();
    assert_eq!(standing.darkvision, Some(60));
    assert_eq!(standing.defenses, ["Resistance: Poison"]);
    assert_eq!(
        standing.saves,
        ["Advantage on saving throws against poison."]
    );
}

#[test]
fn attacks_leave_out_the_spells_with_slots() {
    let attacks = wizard().attacks();
    let names: Vec<&str> = attacks.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["Fire Bolt", "Unarmed Strike"]);
    assert_eq!(
        attacks[0],
        Attack {
            name: "Fire Bolt".into(),
            hit: "+8".into(),
            damage: "2d10 Fire".into(),
            notes: "60 ft., V/S".into(),
        }
    );
}

#[test]
fn spells_have_times_areas_and_slots() {
    let mut core = wizard();
    core.char_caster_progression = "full".into();
    let ball = core.all_spells.iter_mut().find(|s| s.name == "Fireball");
    let ball = ball.unwrap();
    ball.entries = Some(vec![json!("A 20-foot-radius Sphere burns.")]);
    ball.duration = Some(vec![json!({"type": "timed", "concentration": true,
        "duration": {"type": "minute", "amount": 10}})]);
    let lines = core.spell_lines();
    let level = |title: &str, slots: &str| SpellLine::Level(title.into(), slots.into());
    assert!(lines.contains(&level("=== CANTRIPS ===", "(At Will)")));
    assert!(lines.contains(&level("=== 3rd LEVEL ===", "2 Slots OO")));
    let row = |name: &str| {
        lines
            .iter()
            .find_map(|line| match line {
                SpellLine::Spell(spell) if spell.name == name => Some(spell),
                _ => None,
            })
            .unwrap()
    };
    let ball = row("Fireball");
    assert_eq!(ball.range, "60 ft./20 ft. Sphere");
    assert_eq!(ball.duration, "Concentration, up to 10 minutes");
    assert_eq!(ball.notes, "D: 10m, 20 ft. Sphere, V/S");
    assert_eq!((ball.time.as_str(), ball.prepared), ("1A", true));
    assert_eq!(row("Misty Step").time, "1BA");
    assert!(!row("Detect Magic [R]").prepared);
}
