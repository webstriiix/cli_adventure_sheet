//! The open character as a file for a virtual tabletop, in the open format of Adventure
//! Table ("adventure-table/character", version 1). It holds numbers that are worked out,
//! so the table needs neither the server nor the rules.

use serde_json::{Map, Value, json};

use crate::Core;
use crate::models::compendium::Spell;
use crate::sheet::actions_view::{AttackRow, spell_range, spell_text, spell_unit};
use crate::utils::spell_info::higher_dice;

/// The longest name that the format allows.
const LONGEST_NAME: usize = 60;

impl Core {
    /// The name for the file and what goes in it. `None` when no character is open.
    pub fn table_file(&self) -> Option<(String, String)> {
        let c = self.active_character.as_ref()?;
        let save = |ability| self.saving_throw(c, ability).2;
        let mut actions: Vec<Value> = vec![];
        for row in self.attack_rows() {
            actions.extend(self.attack_actions(&row, false));
        }
        for row in self.spell_attack_rows("bonus") {
            actions.extend(self.attack_actions(&row, true));
        }
        // The strongest that always works comes first: it is what a click on an enemy
        // does.
        actions.sort_by_key(|action| {
            let strength = action["damage"].as_str().map_or(0, average);
            (action.get("uses").is_some(), -strength)
        });
        for spell in self.castable_spells(false) {
            actions.extend(self.healing_action(spell));
        }
        let mut file = json!({
            "format": "adventure-table/character",
            "version": 1,
            "name": short(&c.name),
            "about": self.all_classes_display(),
            "hit_points": { "max": c.max_hp.max(1), "now": c.current_hp.max(0) },
            "armor_class": self.calc_ac(c.ability_modifier("dex")),
            "speed": self.base_speed().max(0),
            "initiative": self.initiative().modifier,
            "saves": {
                "strength": save("str"),
                "dexterity": save("dex"),
                "constitution": save("con"),
                "intelligence": save("int"),
                "wisdom": save("wis"),
                "charisma": save("cha"),
            },
            "attacks": self.attacks_per_action(),
            "nimble": self.has_class_feature("Cunning Action"),
            "actions": actions,
        });
        if let Some(look) = look(&self.char_class_name) {
            file["look"] = look.into();
        }
        let text = serde_json::to_string_pretty(&file).ok()?;
        Some((
            format!("{} (Adventure Table).json", file_name(&c.name)),
            text,
        ))
    }

    /// A line of the attack table. A weapon that can also be thrown becomes two actions.
    fn attack_actions(&self, attack: &AttackRow, bonus: bool) -> Vec<Value> {
        let Some(damage) = read_damage(&attack.damage) else {
            return vec![];
        };
        let weapon = attack.kind.contains("Weapon") || attack.kind == "Melee Attack";
        let spell = self
            .all_spells
            .iter()
            .find(|spell| !weapon && spell.name == attack.name);
        let Some(mut common) = self.common(&attack.name, damage, spell) else {
            return vec![];
        };
        if bonus {
            common.insert("bonus".into(), true.into());
        }
        let action = |name: String, kind: Value| {
            let mut action = common.clone();
            action.insert("name".into(), short(&name).into());
            if let Value::Object(kind) = kind {
                action.extend(kind);
            }
            Value::Object(action)
        };
        let name = attack.name.clone();
        let feet = numbers(&attack.range);
        let melee =
            |reach, to_hit: i32| json!({ "type": "melee", "reach": reach, "to_hit": to_hit });
        let ranged =
            |range: u32, to_hit: i32| json!({ "type": "ranged", "range": range, "to_hit": to_hit });
        if let Ok(to_hit) = attack.hit_dc.parse::<i32>() {
            if !weapon {
                let kind = match feet.first() {
                    Some(range) if *range > 5 => ranged(*range, to_hit),
                    _ => melee(5, to_hit),
                };
                return vec![action(name, kind)];
            }
            // "5 ft.", "5 ft. (20/60)", "80/320 ft." or "Ranged", with the long range last.
            if attack.range.starts_with("Ranged") || feet.len() == 2 {
                let range = feet.first().copied().unwrap_or(60).max(5);
                return vec![action(name, ranged(range, to_hit))];
            }
            let reach = feet.first().copied().unwrap_or(5).max(5);
            let mut actions = vec![action(name.clone(), melee(reach, to_hit))];
            if let [_, range, _] = feet[..] {
                actions.push(action(
                    format!("{name} (thrown)"),
                    ranged(range.max(5), to_hit),
                ));
            }
            return actions;
        }
        let (Some((save, dc)), Some(spell)) = (attack.hit_dc.split_once(' '), spell) else {
            return vec![];
        };
        let (Some(save), Ok(dc)) = (save_name(save), dc.parse::<i32>()) else {
            return vec![];
        };
        let text = spell_text(spell).to_lowercase();
        let Some(mut kind) = area(&attack.range, &text) else {
            return vec![];
        };
        kind["type"] = "save".into();
        kind["save"] = save.into();
        kind["dc"] = dc.into();
        kind["half"] = ["half as much", "half damage", "half the damage"]
            .iter()
            .any(|words| text.contains(words))
            .into();
        vec![action(name, kind)]
    }

    /// A spell that gives hit points back as an action or a bonus action.
    fn healing_action(&self, spell: &Spell) -> Option<Value> {
        let bonus = match spell_unit(spell) {
            "action" => false,
            "bonus" => true,
            _ => return None,
        };
        let text = spell_text(spell).to_lowercase();
        let (before, after) = text.split_once("hit points equal to ")?;
        if !before.contains("regain") {
            return None;
        }
        let mut healing = read_damage(after)?;
        if after.contains("spellcasting ability modifier") {
            let ability = self.spellcasting_ability()?;
            let modifier = self.active_character.as_ref()?.ability_modifier(ability);
            healing = format!("{healing}{modifier:+}");
        }
        let mut action = self.common(&spell.name, healing, Some(spell))?;
        let range = numbers(&spell_range(spell)).first().copied().unwrap_or(5);
        let healing = action.remove("damage")?;
        action.insert("healing".into(), healing);
        action.insert("type".into(), "heal".into());
        action.insert("range".into(), range.into());
        action.insert("bonus".into(), bonus.into());
        Some(action.into())
    }

    /// What every kind of action has. `None` for a spell without slots to cast it.
    fn common(
        &self,
        name: &str,
        damage: String,
        spell: Option<&Spell>,
    ) -> Option<Map<String, Value>> {
        let mut action = Map::new();
        action.insert("name".into(), short(name).into());
        action.insert("damage".into(), damage.clone().into());
        let Some(spell) = spell else {
            return Some(action);
        };
        action.insert("magic".into(), true.into());
        if spell.level > 0 {
            let (level, left, pool) = self.slots_for(spell.level)?;
            let stronger = higher_dice(spell).unwrap_or_default();
            let damage = add_dice(&damage, &stronger, level - spell.level);
            action.insert("damage".into(), damage.into());
            action.insert("uses".into(), left.into());
            action.insert("pool".into(), pool.into());
        }
        Some(action)
    }

    /// The lowest slots that can cast a spell of this level: their level, how many are
    /// left, and a name for them.
    fn slots_for(&self, level: i32) -> Option<(i32, i32, String)> {
        let slots = (level..=9).find_map(|level| {
            let index = level as usize - 1;
            let most = self.spell_slots_max_for_slot(index);
            let left = most.saturating_sub(self.spell_slots_used[index]);
            (most > 0).then(|| (level, left.into(), format!("level {level} slots")))
        });
        slots.or_else(|| {
            let pact = self.pact_magic().filter(|pact| pact.slot_level >= level)?;
            let left = (pact.max - pact.expended).max(0);
            Some((pact.slot_level, left, "pact slots".into()))
        })
    }
}

/// The model of the table that fits a class.
fn look(class: &str) -> Option<&'static str> {
    Some(match class.to_lowercase().as_str() {
        "wizard" | "sorcerer" | "warlock" | "druid" => "mage",
        "rogue" | "ranger" | "bard" => "rogue",
        "barbarian" | "monk" => "barbarian",
        "fighter" | "paladin" | "cleric" => "knight",
        _ => return None,
    })
}

fn short(name: &str) -> String {
    name.chars().take(LONGEST_NAME).collect()
}

/// A name without what some systems refuse in the name of a file.
pub(crate) fn file_name(name: &str) -> String {
    let kept = short(name).replace(|c: char| c.is_control() || "/\\:*?\"<>|".contains(c), "_");
    let kept = kept.trim().trim_start_matches('.');
    if kept.is_empty() {
        "Character".into()
    } else {
        kept.into()
    }
}

/// "2x 1d10+3 force" and "4 Bludgeoning" without the words. Of several beams it is one,
/// since the table makes one attack for an action.
fn read_damage(text: &str) -> Option<String> {
    let text = match text.split_once("x ") {
        Some((count, rest)) if count.parse::<u32>().is_ok() => rest,
        _ => text,
    };
    let end = text
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, 'd' | '+' | '-' | ' ')))
        .unwrap_or(text.len());
    let dice = text[..end].replace(' ', "");
    // The word after the dice may begin with a "d".
    let dice = dice.trim_end_matches(['d', '+', '-']);
    terms(dice).map(|_| dice.to_string())
}

/// The parts of "1d8+2d6-1" as count and sides; a number has no sides.
fn terms(dice: &str) -> Option<Vec<(i32, i32)>> {
    let separated = dice.replace('-', "+-");
    separated
        .split('+')
        .filter(|term| !term.is_empty())
        .map(|term| match term.split_once('d') {
            Some((count, sides)) => Some((count.parse().ok()?, sides.parse().ok()?)),
            None => Some((term.parse().ok()?, 0)),
        })
        .collect::<Option<Vec<_>>>()
        .filter(|terms| !terms.is_empty())
}

/// Twice the average, which orders just as well.
fn average(dice: &str) -> i32 {
    let terms = terms(dice).unwrap_or_default();
    let one = |(count, sides): &(i32, i32)| match sides {
        0 => count * 2,
        sides => count * (sides + 1),
    };
    terms.iter().map(one).sum()
}

/// `dice` with `more` added so many times.
fn add_dice(dice: &str, more: &str, times: i32) -> String {
    let (Some(mut all), Some(more), true) = (terms(dice), terms(more), times > 0) else {
        return dice.into();
    };
    for (count, sides) in more {
        match all.iter_mut().find(|(_, same)| *same == sides) {
            Some((has, _)) => *has += count * times,
            None => all.push((count * times, sides)),
        }
    }
    // Numbers after the dice.
    all.sort_by_key(|(_, sides)| *sides == 0);
    let mut text = String::new();
    for (index, (count, sides)) in all.iter().enumerate() {
        match (index, sides) {
            (0, 0) => text += &count.to_string(),
            (0, _) => text += &format!("{count}d{sides}"),
            (_, 0) => text += &format!("{count:+}"),
            _ => text += &format!("{count:+}d{sides}"),
        }
    }
    text
}

fn save_name(ability: &str) -> Option<&'static str> {
    Some(match ability {
        "STR" => "strength",
        "DEX" => "dexterity",
        "CON" => "constitution",
        "INT" => "intelligence",
        "WIS" => "wisdom",
        "CHA" => "charisma",
        _ => return None,
    })
}

/// Where a spell hits, from its range and its text in small letters. `None` for one
/// around the caster, because the table would hurt the caster too.
fn area(range: &str, text: &str) -> Option<Value> {
    let feet = numbers(range).first().copied();
    // A cube that starts at the caster reaches as far as such a cone.
    let shape = |words: &str| {
        if words.contains("line") {
            "line"
        } else {
            "cone"
        }
    };
    if let (Some(long), true) = (
        feet,
        ["cone", "line", "cube"].iter().any(|s| range.contains(s)),
    ) {
        return Some(json!({ shape(range): long.max(5) }));
    }
    let radius = before(text, &["-foot-radius", "-foot radius"]);
    if let Some(feet) = feet {
        // "15 ft. radius" and "15 ft. emanation" start at the caster.
        if ["radius", "emanation", "sphere"]
            .iter()
            .any(|s| range.contains(s))
        {
            return None;
        }
        let cube = before(text, &["-foot cube"]).map(|side| side / 10 * 5);
        return Some(json!({ "range": feet, "radius": radius.or(cube).unwrap_or(0) }));
    }
    if range == "Self" {
        // The shape is only in the text.
        for (words, name) in [
            ("-foot cone", "cone"),
            ("-foot cube", "cone"),
            ("-foot-long", "line"),
        ] {
            if let Some(long) = before(text, &[words]) {
                return Some(json!({ name: long.max(5) }));
            }
        }
        return None;
    }
    Some(json!({ "range": 5, "radius": radius.unwrap_or(0) }))
}

/// The number before the first of some words.
pub(crate) fn before(text: &str, words: &[&str]) -> Option<u32> {
    words.iter().find_map(|word| {
        let start = &text[..text.find(word)?];
        start
            .rsplit(|c: char| !c.is_ascii_digit())
            .next()?
            .parse()
            .ok()
    })
}

fn numbers(text: &str) -> Vec<u32> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter_map(|number| number.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheet::test_sheets::{spell, wizard};

    /// The test wizard with slots and hit points.
    fn caster() -> Core {
        let mut core = wizard();
        let character = core.active_character.as_mut().unwrap();
        character.max_hp = 30;
        character.current_hp = 12;
        core.char_caster_progression = "full".into();
        core
    }

    fn know(core: &mut Core, spell: Spell) {
        core.char_spells
            .push(crate::models::character::CharacterSpell {
                spell_id: spell.id,
                is_prepared: true,
                ..Default::default()
            });
        core.all_spells.push(spell);
    }

    fn file(core: &Core) -> Value {
        serde_json::from_str(&core.table_file().unwrap().1).unwrap()
    }

    fn named(file: &Value, name: &str) -> Value {
        let mut actions = file["actions"].as_array().unwrap().iter();
        actions.find(|a| a["name"] == name).unwrap().clone()
    }

    #[test]
    fn a_wizard_comes_with_spells_and_slots() {
        let mut core = caster();
        core.spell_slots_used[2] = 1;
        assert_eq!(core.table_file().unwrap().0, "Biru (Adventure Table).json");
        let file = file(&core);
        assert_eq!(file["format"], "adventure-table/character");
        assert_eq!(file["look"], "mage");
        assert_eq!(file["hit_points"], json!({ "max": 30, "now": 12 }));
        assert_eq!(
            (&file["armor_class"], &file["initiative"]),
            (&json!(13), &json!(3))
        );
        assert_eq!(file["saves"]["intelligence"], 5);
        let names: Vec<_> = file["actions"]
            .as_array()
            .unwrap()
            .iter()
            .map(|a| &a["name"])
            .collect();
        assert_eq!(names, ["Fire Bolt", "Unarmed Strike", "Fireball"]);
        assert_eq!(
            named(&file, "Fire Bolt"),
            json!({ "name": "Fire Bolt", "type": "ranged", "range": 60, "to_hit": 8,
                    "damage": "2d10", "magic": true })
        );
        assert_eq!(
            named(&file, "Fireball"),
            json!({ "name": "Fireball", "type": "save", "range": 60, "radius": 0,
                    "save": "dexterity", "dc": 16, "half": false, "damage": "8d6",
                    "uses": 1, "pool": "level 3 slots", "magic": true })
        );
    }

    #[test]
    fn healing_and_bonus_actions_come_along() {
        let mut core = caster();
        know(
            &mut core,
            spell(
                20,
                "Mend Flesh",
                1,
                "bonus",
                "A creature regains a number of Hit Points equal to {@dice 2d4} plus your spellcasting ability modifier.",
            ),
        );
        know(
            &mut core,
            spell(
                21,
                "Floating Mace",
                2,
                "bonus",
                "Make a melee spell attack. It deals {@damage 1d8} Force damage.",
            ),
        );
        let file = file(&core);
        assert_eq!(
            named(&file, "Mend Flesh"),
            json!({ "name": "Mend Flesh", "type": "heal", "range": 60, "healing": "2d4+5",
                    "bonus": true, "uses": 4, "pool": "level 1 slots", "magic": true })
        );
        assert_eq!(named(&file, "Floating Mace")["bonus"], true);
    }

    #[test]
    fn a_higher_slot_makes_a_spell_stronger() {
        let mut core = caster();
        // Only slots of level 3, as a Warlock has.
        core.char_spell_slots = vec![vec![0, 0, 2]; 5];
        let mut fan = spell(
            20,
            "Flame Fan",
            1,
            "action",
            "Each creature in a 15-foot cone makes a Dexterity saving throw, taking {@damage 3d6} Fire damage, or half as much.",
        );
        fan.range = Some(json!({"type": "cone", "distance": {"type": "feet", "amount": 15}}));
        fan.entries_higher_lvl =
            Some(json!([{"type": "entries", "entries": ["More by {@scaledamage 3d6|1-9|1d6}."]}]));
        know(&mut core, fan);
        let fan = named(&file(&core), "Flame Fan");
        assert_eq!((&fan["damage"], &fan["cone"]), (&json!("5d6"), &json!(15)));
        assert_eq!((&fan["half"], &fan["uses"]), (&json!(true), &json!(2)));
        assert!(fan.get("range").is_none());
    }

    #[test]
    fn a_spell_without_slots_stays_away() {
        let mut core = caster();
        core.char_caster_progression = String::new();
        let file = file(&core);
        let actions = file["actions"].as_array().unwrap();
        assert!(actions.iter().all(|a| a["name"] != "Fireball"));
    }

    #[test]
    fn exhaustion_does_not_change_the_table_file() {
        for source in ["PHB", "XPHB"] {
            // The fixture has no classes: this Wizard is the primary class of the sheet.
            let mut core = caster();
            core.classes = vec![
                serde_json::from_value(json!({
                    "id": 1, "name": "Wizard", "source_slug": source, "hit_die": 6,
                    "skill_choices": null, "starting_equipment": null,
                }))
                .unwrap(),
            ];
            core.active_class_id = 1;
            core.active_character = Some(crate::models::character::Character::default());
            let before = file(&core);
            core.exhaustion = 3;
            core.conditions = vec!["Exhaustion".into()];
            assert_eq!(file(&core), before, "{source}");
        }
    }

    #[test]
    fn nothing_open_gives_no_file() {
        let mut core = caster();
        core.active_character = None;
        assert_eq!(core.table_file(), None);
    }

    #[test]
    fn reads_and_adds_dice() {
        for (text, damage) in [
            ("2x 1d10+3 force", Some("1d10+3")),
            ("1d8+3 Slashing", Some("1d8+3")),
            ("1d8-1", Some("1d8-1")),
            ("4 Bludgeoning", Some("4")),
            ("2d4 damage", Some("2d4")),
            ("--", None),
        ] {
            assert_eq!(read_damage(text).as_deref(), damage, "{text}");
        }
        assert_eq!(add_dice("8d6", "1d6", 2), "10d6");
        assert_eq!(add_dice("2d8+4", "1d6", 1), "2d8+1d6+4");
        assert_eq!(add_dice("2d8", "", 3), "2d8");
        assert!(average("2d10") > average("1d10+3"));
    }

    #[test]
    fn reads_areas() {
        let ball = "everyone in a 20-foot-radius sphere";
        for (range, text, is) in [
            ("150 ft.", ball, json!({ "range": 150, "radius": 20 })),
            (
                "60 ft.",
                "one creature",
                json!({ "range": 60, "radius": 0 }),
            ),
            (
                "60 ft.",
                "in a 10-foot cube",
                json!({ "range": 60, "radius": 5 }),
            ),
            ("15 ft. cone", "a 15-foot cone", json!({ "cone": 15 })),
            ("100 ft. line", "", json!({ "line": 100 })),
            ("Self", "flames in a 15-foot cone", json!({ "cone": 15 })),
            ("Touch", "one creature", json!({ "range": 5, "radius": 0 })),
        ] {
            assert_eq!(area(range, text), Some(is), "{range}, {text}");
        }
    }

    #[test]
    fn what_surrounds_the_caster_is_left_out() {
        assert_eq!(area("15 ft. emanation", ""), None);
        assert_eq!(area("Self", "a 30-foot emanation"), None);
    }

    #[test]
    fn file_names_suit_every_system() {
        assert_eq!(file_name("Cao Cao"), "Cao Cao");
        assert_eq!(file_name("../a:b?"), "_a_b_");
        assert_eq!(file_name(" "), "Character");
    }
}
