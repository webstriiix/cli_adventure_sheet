//! Walking speed and the other movement types, with every part that makes them.
//!
//! One list of parts gives both the total and the lines that explain it, so the
//! two cannot disagree. Exports and the printed sheet use the part from the
//! character's own choices only, without Exhaustion and conditions.

use serde_json::Value;

use crate::Core;
use crate::models::compendium::{Race, Subrace};
use crate::utils::weapon_properties::parse_property_code;

/// How one part changes the speed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeedChange {
    /// The species speed, which starts the list.
    Base(i32),
    /// Raised to this speed, and never lowered.
    RaiseTo(i32),
    Add(i32),
    /// Half of the speed so far, rounded down.
    Halve,
    Zero,
}

/// One part of the speed: where it comes from and what it does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpeedPart {
    pub name: String,
    pub change: SpeedChange,
}

fn part(name: impl Into<String>, change: SpeedChange) -> SpeedPart {
    SpeedPart {
        name: name.into(),
        change,
    }
}

/// The speed after one change. It is never below 0.
fn apply(total: i32, change: SpeedChange) -> i32 {
    let total = match change {
        SpeedChange::Base(feet) => feet,
        SpeedChange::RaiseTo(feet) => total.max(feet),
        SpeedChange::Add(feet) => total + feet,
        SpeedChange::Halve => total / 2,
        SpeedChange::Zero => 0,
    };
    total.max(0)
}

fn total(parts: &[SpeedPart]) -> i32 {
    parts
        .iter()
        .fold(0, |total, part| apply(total, part.change))
}

/// Feet of a walking speed: a number, a text such as "30", or an object with "walk".
fn walk_feet(value: &Value) -> Option<i32> {
    match value {
        Value::Number(n) => n.as_i64().map(|n| n as i32),
        Value::String(text) => text.trim().parse().ok(),
        Value::Object(map) => map.get("walk").and_then(walk_feet),
        _ => None,
    }
}

/// Feet of one movement type, such as "fly". `true` means the walking speed.
fn movement_feet(value: &Value, key: &str, walk: i32) -> Option<i64> {
    match value.get(key)? {
        Value::Bool(true) => Some(i64::from(walk)),
        Value::Number(n) => n.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        Value::Object(map) => map.get("number")?.as_i64(),
        _ => None,
    }
}

/// The speed that a sentence of a lineage raises the speed to, such as the
/// one that says the speed increases to 35 feet. Sentences about other movement
/// types, or about reducing the speed, give nothing.
fn raised_speed(sentence: &str) -> Option<i32> {
    let text = sentence.to_lowercase();
    let other_movement = ["fly", "swim", "climb", "reduce"]
        .iter()
        .any(|word| text.contains(word));
    if other_movement || !text.contains("speed") || !text.contains("feet") {
        return None;
    }
    let after = text.split("increases to ").nth(1)?;
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn describe(part: &SpeedPart) -> String {
    match part.change {
        SpeedChange::Base(feet) => format!("{}: {feet} ft", part.name),
        SpeedChange::RaiseTo(feet) => format!("{}: raises it to {feet} ft", part.name),
        SpeedChange::Add(feet) => format!("{}: {feet:+} ft", part.name),
        SpeedChange::Halve => format!("{}: half", part.name),
        SpeedChange::Zero => format!("{}: speed is 0", part.name),
    }
}

impl Core {
    fn chosen_race(&self) -> Option<&Race> {
        let id = self.active_character.as_ref()?.race_id?;
        self.races.iter().find(|r| r.id == id)
    }

    fn chosen_subrace(&self) -> Option<&Subrace> {
        let id = self.active_character.as_ref()?.subrace_id?;
        self.subraces.iter().find(|s| s.id == id)
    }

    /// The species speed. A subrace with its own walking speed wins over the race.
    fn species_part(&self) -> SpeedPart {
        let race = self.chosen_race();
        let subrace = self.chosen_subrace();
        let subrace_walk = subrace.and_then(|s| s.speed.as_ref()).and_then(walk_feet);
        let feet = subrace_walk
            .or_else(|| race.and_then(|r| walk_feet(&r.speed)))
            .unwrap_or(30);
        let name = match (race, subrace) {
            (Some(race), Some(sub)) if subrace_walk.is_some() => {
                if sub.name.starts_with(&race.name) {
                    sub.name.clone()
                } else {
                    format!("{} ({})", race.name, sub.name)
                }
            }
            (Some(race), _) => race.name.clone(),
            _ => "Species".to_string(),
        };
        part(name, SpeedChange::Base(feet))
    }

    /// Speed raised by the lineage, at level 1, 3 and 5 of the character.
    fn lineage_parts(&self, level: i32) -> Vec<SpeedPart> {
        let Some(lineage) = &self.char_race_lineage else {
            return Vec::new();
        };
        [
            (&lineage.level_1_benefit, 1),
            (&lineage.level_3_benefit, 3),
            (&lineage.level_5_benefit, 5),
        ]
        .into_iter()
        .filter(|(_, from)| level >= *from)
        .filter_map(|(text, _)| text.as_deref())
        .flat_map(|text| text.split('.'))
        .filter_map(raised_speed)
        .map(|feet| part(lineage.lineage_name.clone(), SpeedChange::RaiseTo(feet)))
        .collect()
    }

    /// Heavy armor that needs more Strength than the character has: -10 feet.
    /// The server does not send the requirement, so the names are checked here.
    /// The 2014 dwarves are not held back by it.
    fn heavy_armor_parts(&self) -> Vec<SpeedPart> {
        let dwarf_2014 = self.chosen_race().is_some_and(|r| {
            r.name.starts_with("Dwarf") && !r.source_slug.eq_ignore_ascii_case("XPHB")
        });
        let Some(strength) = self.active_character.as_ref().map(|c| c.strength) else {
            return Vec::new();
        };
        if dwarf_2014 {
            return Vec::new();
        }
        self.char_inventory
            .iter()
            .filter(|inv| inv.is_equipped)
            .filter_map(|inv| {
                let item = self.all_items.iter().find(|i| i.id == inv.item_id)?;
                let kind = parse_property_code(item.item_type.as_deref().unwrap_or(""));
                if kind != "HA" {
                    return None;
                }
                let name = item.name.to_lowercase();
                let need = if name.contains("mithral") {
                    return None;
                } else if name.contains("chain mail") {
                    13
                } else if name.contains("splint") || name.contains("plate") {
                    15
                } else {
                    return None;
                };
                (strength < need).then(|| {
                    part(
                        format!("{} needs STR {need}", item.name),
                        SpeedChange::Add(-10),
                    )
                })
            })
            .collect()
    }

    /// The parts from the character's own choices, in order: species, lineage,
    /// class features, feats, and armor. No Exhaustion and no conditions.
    pub fn own_speed_parts(&self) -> Vec<SpeedPart> {
        let mut parts = vec![self.species_part()];
        let level = self.character_level();
        parts.extend(self.lineage_parts(level));

        let worn = self.worn();
        if !worn.heavy {
            if self.has_passive("Barbarian", "Fast Movement") {
                parts.push(part("Fast Movement (Barbarian)", SpeedChange::Add(10)));
            }
            if let Some(roving) = self.passive("Ranger", "Roving") {
                // Tasha's version gives 5 feet, the 2024 class 10.
                let feet = if roving.text.contains("by 5") { 5 } else { 10 };
                parts.push(part("Roving (Ranger)", SpeedChange::Add(feet)));
            }
        }
        if !worn.armor
            && !worn.shield
            && let Some(monk) = self.passive("Monk", "Unarmored Movement")
        {
            let feet = match monk.class_level {
                18.. => 30,
                14.. => 25,
                10.. => 20,
                6.. => 15,
                _ => 10,
            };
            parts.push(part("Unarmored Movement (Monk)", SpeedChange::Add(feet)));
        }
        // Oath of Glory; the 2014 feature has the same bonus.
        if self.has_passive("Paladin", "Aura of Alacrity") {
            parts.push(part("Aura of Alacrity (Paladin)", SpeedChange::Add(10)));
        }
        if self.has_passive("Rogue", "Superior Mobility") {
            parts.push(part("Superior Mobility (Rogue)", SpeedChange::Add(10)));
        }
        if self.has_feat("Speedy") {
            parts.push(part("Speedy (feat)", SpeedChange::Add(10)));
        } else if self.has_feat("Mobile") {
            parts.push(part("Mobile (feat)", SpeedChange::Add(10)));
        }
        if self.has_feat("Boon of Speed") {
            parts.push(part("Boon of Speed (feat)", SpeedChange::Add(30)));
        }
        if self.has_feat("Mark of Passage") {
            parts.push(part("Mark of Passage (feat)", SpeedChange::Add(5)));
        }
        parts.extend(self.heavy_armor_parts());
        parts
    }

    /// Every part of the speed: the own parts, then Exhaustion, then the
    /// conditions that stop movement.
    pub fn speed_parts(&self) -> Vec<SpeedPart> {
        let mut parts = self.own_speed_parts();
        let level = self.exhaustion;
        if level > 0 {
            let name = format!("Exhaustion {level}");
            if self.sheet_uses_2024_rules() {
                parts.push(part(name, SpeedChange::Add(-5 * level)));
            } else if level >= 5 {
                parts.push(part(name, SpeedChange::Zero));
            } else if level >= 2 {
                parts.push(part(name, SpeedChange::Halve));
            }
        }
        let uses_2024 = self.sheet_uses_2024_rules();
        for condition in &self.conditions {
            let stops = matches!(
                condition.as_str(),
                "Grappled" | "Restrained" | "Paralyzed" | "Petrified" | "Unconscious"
            ) || (condition.as_str() == "Stunned" && !uses_2024);
            if stops {
                parts.push(part(condition.clone(), SpeedChange::Zero));
            }
        }
        parts
    }

    /// Walking speed: the own parts only. Exports and the printed sheet keep it.
    pub fn base_speed(&self) -> i32 {
        total(&self.own_speed_parts())
    }

    /// Walking speed as the sheet shows it, with Exhaustion and conditions.
    pub fn speed(&self) -> i32 {
        total(&self.speed_parts())
    }

    /// Flying, swimming, climbing and burrowing speeds. A subrace that gives one
    /// wins over the race. `true` means the walking speed.
    pub fn other_speeds(&self) -> Vec<(&'static str, i64)> {
        let walk = self.base_speed();
        let race = self.chosen_race().map(|r| &r.speed);
        let subrace = self.chosen_subrace().and_then(|s| s.speed.as_ref());
        [
            ("fly", "Flying"),
            ("swim", "Swimming"),
            ("climb", "Climbing"),
            ("burrow", "Burrowing"),
        ]
        .into_iter()
        .filter_map(|(key, label)| {
            let feet = subrace
                .and_then(|v| movement_feet(v, key, walk))
                .or_else(|| race.and_then(|v| movement_feet(v, key, walk)))?;
            Some((label, feet))
        })
        .collect()
    }

    /// The speed in lines: one part each, then the total, then the other movement
    /// types, then the movement that heavy armor or a shield keeps from counting.
    pub fn speed_description(&self) -> String {
        let mut lines: Vec<String> = self.speed_parts().iter().map(describe).collect();
        lines.push(format!("Total: {} ft", self.speed()));

        // Exhaustion and conditions reach the other movement types too, but not
        // the parts of the own speed, which the flying speed does not have.
        let own = self.own_speed_parts().len();
        let status = self.speed_parts()[own..].to_vec();
        let others = self.other_speeds();
        if !others.is_empty() {
            lines.push(String::new());
            lines.extend(others.iter().map(|(label, feet)| {
                let feet = status
                    .iter()
                    .fold(*feet as i32, |feet, part| apply(feet, part.change));
                format!("{label}: {feet} ft")
            }));
        }

        let worn = self.worn();
        let mut notes = Vec::new();
        if worn.heavy {
            let heavy: Vec<&str> = [
                ("Barbarian", "Fast Movement", "Fast Movement"),
                ("Ranger", "Roving", "Roving"),
            ]
            .into_iter()
            .filter(|(class, feature, _)| self.has_passive(class, feature))
            .map(|(_, _, name)| name)
            .collect();
            if !heavy.is_empty() {
                notes.push(format!(
                    "Not counted: {}, because of heavy armor.",
                    heavy.join(", ")
                ));
            }
        }
        if (worn.armor || worn.shield) && self.has_passive("Monk", "Unarmored Movement") {
            notes
                .push("Not counted: Unarmored Movement, because of armor or a shield.".to_string());
        }
        if !notes.is_empty() {
            lines.push(String::new());
            lines.extend(notes);
        }
        lines.join("\n")
    }
}
