//! Combat facts read out of a spell's rules text.
//!
//! The API returns the spell text but no structured attack, save or damage
//! fields, so the Spells tab derives them from the 5e-tools entries.

use crate::models::compendium::Spell;
use crate::sheet::actions_view::raw_strings;

const ABILITIES: [(&str, &str); 6] = [
    ("strength", "STR"),
    ("dexterity", "DEX"),
    ("constitution", "CON"),
    ("intelligence", "INT"),
    ("wisdom", "WIS"),
    ("charisma", "CHA"),
];

const DAMAGE_TYPES: [&str; 13] = [
    "acid",
    "bludgeoning",
    "cold",
    "fire",
    "force",
    "lightning",
    "necrotic",
    "piercing",
    "poison",
    "psychic",
    "radiant",
    "slashing",
    "thunder",
];

/// Character levels at which cantrip damage goes up.
const CANTRIP_UPGRADE_LEVELS: [i32; 3] = [5, 11, 17];

/// How a spell is resolved against a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpellCheck {
    /// The caster makes a spell attack roll.
    Attack,
    /// The target makes a saving throw with this ability ("DEX").
    Save(&'static str),
}

/// Attack roll or saving throw the spell calls for, if any.
pub fn spell_check(spell: &Spell) -> Option<SpellCheck> {
    let text = entries_text(spell).to_lowercase();
    if text.contains("spell attack") {
        return Some(SpellCheck::Attack);
    }
    ABILITIES
        .iter()
        .filter_map(|(name, short)| {
            let phrase = format!("{name} saving throw");
            // "Dexterity saving throws" describes a bonus or penalty (Haste,
            // Slow), not a save against this spell.
            text.match_indices(&phrase)
                .find(|(at, _)| !text[at + phrase.len()..].starts_with('s'))
                .map(|(at, _)| (at, *short))
        })
        .min_by_key(|(at, _)| *at)
        .map(|(_, short)| SpellCheck::Save(short))
}

/// Damage or healing at the spell's base level, e.g. `8d6 fire` or
/// `2d8 healing`. Cantrips scale with the character's total level.
pub fn spell_effect(spell: &Spell, character_level: i32) -> Option<String> {
    let text = entries_text(spell);

    let base = tag_value(&text, "{@damage ");
    let upgraded = (spell.level == 0)
        .then(|| cantrip_upgrade(spell, character_level))
        .flatten();
    if let Some(dice) = upgraded.or_else(|| base.as_ref().map(|(dice, _)| dice.clone())) {
        let kind = match &base {
            Some((_, after)) => damage_type(after),
            None => damage_type(&higher_level_text(spell)),
        };
        return Some(match kind {
            Some(kind) => format!("{dice} {kind}"),
            None => dice,
        });
    }

    let (dice, _) = tag_value(&text, "{@dice ")?;
    let before = text.split("{@dice ").next()?.to_lowercase();
    before.contains("regain").then(|| format!("{dice} healing"))
}

/// Whether the spellcasting modifier is added to the dice of [`spell_effect`],
/// which leaves it out, as in "{@dice 2d8} plus your spellcasting ability
/// modifier".
pub fn adds_spell_modifier(spell: &Spell) -> bool {
    let text = entries_text(spell);
    ["{@damage ", "{@dice "]
        .iter()
        .find_map(|tag| tag_value(&text, tag))
        .is_some_and(|(_, after)| {
            let after = after.trim_start().to_lowercase();
            ["plus your spellcasting", "+ your spellcasting"]
                .iter()
                .any(|p| after.starts_with(p))
        })
}

/// The dice tag of a spell's higher levels, such as "{@scaledamage 8d6|3-9|1d6}".
struct HigherTag {
    /// The dice added, e.g. "1d6".
    dice: String,
    /// The levels of a list such as "2,4,6", or `None` for a range, which adds at
    /// every level above the spell's own.
    levels: Option<Vec<i32>>,
}

fn higher_tag(spell: &Spell) -> Option<HigherTag> {
    let mut raw = String::new();
    raw_strings(spell.entries_higher_lvl.as_ref()?, &mut raw);
    let tag = ["{@scaledamage ", "{@scaledice "]
        .iter()
        .find_map(|tag| raw.split_once(tag))?
        .1;
    let parts: Vec<_> = tag.split('}').next()?.split('|').collect();
    let levels = parts.get(1)?;
    // Entries that are not numbers are left out of a list.
    let levels = levels.contains(',').then(|| {
        levels
            .split(',')
            .filter_map(|level| level.trim().parse().ok())
            .collect()
    });
    Some(HigherTag {
        dice: parts.get(2)?.to_string(),
        levels,
    })
}

/// What a higher slot adds for every level, from "{@scaledamage 8d6|3-9|1d6}".
/// A list of levels such as "2,4,6" adds at some levels only, so it has none
/// here; the export of the sheet relies on that.
pub fn higher_dice(spell: &Spell) -> Option<String> {
    let tag = higher_tag(spell)?;
    tag.levels.is_none().then_some(tag.dice)
}

/// Whether the spell adds dice in a higher slot at all.
pub fn has_higher_dice(spell: &Spell) -> bool {
    higher_tag(spell).is_some_and(|tag| !tag.dice.trim().is_empty())
}

/// The dice a slot of level `slot` adds to the spell, and how many times they
/// are added. A range adds at every level above the spell's own. A list adds
/// one more time at each listed level after the first, so "2,4,6,8" gives no
/// extra dice at level 2 and 3, and one at 4 and 5. `None` when the slot adds
/// nothing or the tag cannot be read.
pub fn higher_dice_at(spell: &Spell, slot: i32) -> Option<(String, u32)> {
    let tag = higher_tag(spell)?;
    if tag.dice.trim().is_empty() {
        return None;
    }
    let times = match &tag.levels {
        Some(levels) if levels.is_empty() => return None,
        Some(levels) => {
            let reached = levels.iter().filter(|level| **level <= slot).count();
            u32::try_from(reached.saturating_sub(1)).ok()?
        }
        None => u32::try_from(slot - spell.level).ok()?,
    };
    Some((tag.dice, times))
}

/// Cantrip dice for this level, from "levels 5 ({@damage 2d10}), 11 (...)".
fn cantrip_upgrade(spell: &Spell, character_level: i32) -> Option<String> {
    let steps = CANTRIP_UPGRADE_LEVELS
        .iter()
        .filter(|&&level| character_level >= level)
        .count();
    // Older spells say this in their main text.
    let text = format!("{}\n{}", entries_text(spell), higher_level_text(spell));
    let dice: Vec<&str> = text
        .split("({@damage ")
        .skip(1)
        .filter_map(|rest| rest.split('}').next())
        .collect();
    steps
        .checked_sub(1)
        .and_then(|i| dice.get(i))
        .map(|dice| dice.trim().to_string())
}

/// Value of the first `tag` and the text that follows it.
fn tag_value(text: &str, tag: &str) -> Option<(String, String)> {
    let rest = &text[text.find(tag)? + tag.len()..];
    let end = rest.find('}')?;
    let value = rest[..end].split('|').next()?.trim().to_string();
    Some((value, rest[end + 1..].to_string()))
}

/// The first damage type named in the sentence `text` starts with.
fn damage_type(text: &str) -> Option<&'static str> {
    text.split('.')
        .next()?
        .split(|c: char| !c.is_alphabetic())
        .find_map(|word| {
            DAMAGE_TYPES
                .iter()
                .find(|kind| kind.eq_ignore_ascii_case(word))
                .copied()
        })
}

fn entries_text(spell: &Spell) -> String {
    let mut out = Vec::new();
    for entry in spell.entries.iter().flatten() {
        collect_strings(entry, &mut out);
    }
    out.join("\n")
}

fn higher_level_text(spell: &Spell) -> String {
    let mut out = Vec::new();
    if let Some(entries) = &spell.entries_higher_lvl {
        collect_strings(entries, &mut out);
    }
    out.join("\n")
}

/// Every string below `value`, with its 5e-tools tags still in place.
fn collect_strings<'a>(value: &'a serde_json::Value, out: &mut Vec<&'a str>) {
    match value {
        serde_json::Value::String(s) => out.push(s),
        serde_json::Value::Array(items) => items.iter().for_each(|v| collect_strings(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| collect_strings(v, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn spell(level: i32, entries: serde_json::Value, higher: serde_json::Value) -> Spell {
        serde_json::from_value(json!({
            "id": 1, "name": "Test", "source_id": 1, "level": level, "school": "V",
            "entries": entries, "entries_higher_lvl": higher,
        }))
        .unwrap()
    }

    #[test]
    fn save_spell_has_ability_and_damage() {
        let fireball = spell(
            3,
            json!([
                "Creatures nearby roll a Dexterity saving throw or burn for {@damage 8d6} Fire damage."
            ]),
            json!(null),
        );
        assert_eq!(spell_check(&fireball), Some(SpellCheck::Save("DEX")));
        assert_eq!(spell_effect(&fireball, 5).as_deref(), Some("8d6 fire"));
    }

    #[test]
    fn cantrip_damage_follows_the_character_level() {
        let fire_bolt = spell(
            0,
            json!(["A ranged spell attack that burns for {@damage 1d10} Fire damage."]),
            json!([{"type": "entries", "entries": ["Stronger at levels 5 ({@damage 2d10}), 11 ({@damage 3d10}), 17 ({@damage 4d10})."]}]),
        );
        assert_eq!(spell_check(&fire_bolt), Some(SpellCheck::Attack));
        for (level, expected) in [
            (4, "1d10 fire"),
            (8, "2d10 fire"),
            (11, "3d10 fire"),
            (20, "4d10 fire"),
        ] {
            assert_eq!(spell_effect(&fire_bolt, level).as_deref(), Some(expected));
        }
    }

    #[test]
    fn healing_is_labelled_and_other_dice_are_not() {
        let cure = spell(
            1,
            json!([
                "A creature you touch regains Hit Points equal to {@dice 2d8} plus your modifier."
            ]),
            json!(null),
        );
        assert_eq!(spell_effect(&cure, 1).as_deref(), Some("2d8 healing"));
        let bane = spell(
            1,
            json!(["Subtract {@dice 1d4} from the roll."]),
            json!(null),
        );
        assert_eq!(spell_effect(&bane, 1), None);
    }

    #[test]
    fn a_bonus_to_saves_is_not_a_save() {
        let haste = spell(
            3,
            json!(["The target has Advantage on Dexterity saving throws."]),
            json!(null),
        );
        assert_eq!(spell_check(&haste), None);
    }

    #[test]
    fn a_list_of_levels_adds_dice_only_at_the_listed_levels() {
        let list = spell(
            1,
            json!(["Deal {@damage 3d6} Fire damage."]),
            json!([{"type": "entries", "entries": ["More: {@scaledamage 3d6|2,4,6,8|1d6}."]}]),
        );
        let at = |slot| higher_dice_at(&list, slot);
        assert_eq!(at(2), Some(("1d6".into(), 0)));
        assert_eq!(at(3), Some(("1d6".into(), 0)));
        assert_eq!(at(4), Some(("1d6".into(), 1)));
        assert_eq!(at(5), Some(("1d6".into(), 1)));
        assert_eq!(at(9), Some(("1d6".into(), 3)));
    }

    #[test]
    fn the_export_keeps_a_list_without_dice() {
        let list = spell(
            1,
            json!(["Deal {@damage 3d6} Fire damage."]),
            json!([{"type": "entries", "entries": ["More: {@scaledamage 3d6|2,4,6,8|1d6}."]}]),
        );
        assert_eq!(higher_dice(&list), None);
        let range = spell(
            1,
            json!(["Deal {@damage 3d6} Fire damage."]),
            json!([{"type": "entries", "entries": ["More: {@scaledamage 3d6|2-9|1d6}."]}]),
        );
        assert_eq!(higher_dice(&range).as_deref(), Some("1d6"));
    }

    #[test]
    fn a_broken_tag_adds_nothing_and_does_not_panic() {
        let text = |tag: &str| {
            spell(
                1,
                json!(["Deal {@damage 3d6} Fire damage."]),
                json!([{"type": "entries", "entries": [format!("More: {tag}.")]}]),
            )
        };
        assert_eq!(
            higher_dice_at(&text("{@scaledamage 3d6|two,four|1d6}"), 5),
            None
        );
        assert_eq!(higher_dice_at(&text("{@scaledamage 3d6|2,4|}"), 5), None);
        assert_eq!(higher_dice_at(&text("{@scaledamage |2-9|}"), 5), None);
        assert!(!has_higher_dice(&text("{@scaledamage |2-9|}")));
        assert!(!has_higher_dice(&text("{@scaledamage 3d6")));
    }
}
