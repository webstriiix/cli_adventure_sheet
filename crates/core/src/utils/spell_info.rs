//! Combat facts read out of a spell's rules text.
//!
//! The API returns the spell text but no structured attack, save or damage
//! fields, so the Spells tab derives them from the 5e-tools entries.

use crate::models::compendium::Spell;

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

/// "1A" for an action, "1BA" for a bonus action, "10m" for ten minutes.
pub fn short_casting_time(spell: &Spell) -> String {
    if let Some(ct) = &spell.casting_time
        && let Some(first) = ct.first()
    {
        let num = first.get("number").and_then(|n| n.as_i64()).unwrap_or(1);
        let unit = first
            .get("unit")
            .and_then(|u| u.as_str())
            .unwrap_or("action");
        return match unit {
            "action" => format!("{}A", num),
            "bonus" => format!("{}BA", num),
            "reaction" => format!("{}R", num),
            "minute" => format!("{}m", num),
            "hour" => format!("{}h", num),
            other => format!("{}{}", num, other),
        };
    }
    "1A".to_string()
}

/// "60ft.", "Touch" or "Self".
pub fn short_range(spell: &Spell) -> String {
    if let Some(range) = &spell.range
        && let Some(rtype) = range.get("type").and_then(|t| t.as_str())
    {
        match rtype {
            "point" => {
                if let Some(dist) = range.get("distance") {
                    let amount = dist.get("amount").and_then(|a| a.as_i64());
                    let dtype = dist.get("type").and_then(|t| t.as_str()).unwrap_or("");
                    return match (amount, dtype) {
                        (Some(a), "feet") => format!("{}ft.", a),
                        (Some(a), "miles") => format!("{}mi.", a),
                        (None, "touch") => "Touch".to_string(),
                        (None, "self") => "Self".to_string(),
                        (Some(a), t) => format!("{}{}", a, t),
                        _ => dtype.to_string(),
                    };
                }
            }
            "special" => return "Special".to_string(),
            "self" => return "Self".to_string(),
            _ => {}
        }
    }
    "Self".to_string()
}

/// Duration, components and ritual: "C: 10m, V/S/M, R". C is concentration.
pub fn short_notes(spell: &Spell) -> String {
    let mut parts: Vec<String> = Vec::new();

    // Duration prefix
    if let Some(dur) = &spell.duration
        && let Some(first) = dur.first()
    {
        let dtype = first.get("type").and_then(|t| t.as_str()).unwrap_or("");
        if dtype == "timed" {
            let amount = first
                .get("duration")
                .and_then(|d| d.get("amount"))
                .and_then(|a| a.as_i64())
                .unwrap_or(0);
            let unit = first
                .get("duration")
                .and_then(|d| d.get("type"))
                .and_then(|t| t.as_str())
                .unwrap_or("");
            let unit_short = match unit {
                "round" => "Rnd",
                "minute" => "m",
                "hour" => "h",
                "day" => "d",
                other => other,
            };
            if first
                .get("concentration")
                .and_then(|c| c.as_bool())
                .unwrap_or(false)
            {
                parts.push(format!("C: {}{}", amount, unit_short));
            } else {
                parts.push(format!("D: {}{}", amount, unit_short));
            }
        }
    }

    // Components
    if let Some(comp) = &spell.components {
        let mut comp_parts: Vec<&str> = Vec::new();
        if comp.get("v").and_then(|v| v.as_bool()).unwrap_or(false) {
            comp_parts.push("V");
        }
        if comp.get("s").and_then(|v| v.as_bool()).unwrap_or(false) {
            comp_parts.push("S");
        }
        if comp.get("m").is_some() {
            comp_parts.push("M");
        }
        if !comp_parts.is_empty() {
            parts.push(comp_parts.join("/"));
        }
    }

    if spell.ritual.unwrap_or(false) {
        parts.push("R".to_string());
    }

    parts.join(", ")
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
}
