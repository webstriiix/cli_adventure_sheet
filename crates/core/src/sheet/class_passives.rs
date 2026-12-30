//! Class features that change numbers on the sheet all the time: Armor Class,
//! speed, initiative, saving throws, skill checks and martial arts attacks.
//!
//! Everything is derived from the features the character has at its current
//! level, and nothing here is stored. Features that cost an action or a use
//! belong to the Actions tab instead.

use crate::Core;
use crate::models::character::Character;
use crate::models::compendium::{Feat, Item, json_array_to_text};
use crate::models::rules;
use crate::utils::weapon_properties::parse_property_code;

/// A feature together with the class that grants it.
struct Passive {
    class_level: i32,
    text: String,
}

/// Armor and shield currently equipped.
#[derive(Default)]
pub(crate) struct Worn {
    pub armor: bool,
    pub heavy: bool,
    pub shield: bool,
}

/// Initiative as shown on the sheet.
pub struct Initiative {
    pub modifier: i32,
    pub advantage: bool,
}

/// Simple melee weapons without Two-Handed or Heavy, plus the Shortsword:
/// monk weapons in both editions.
const MONK_WEAPONS: &[&str] = &[
    "club",
    "dagger",
    "handaxe",
    "javelin",
    "light hammer",
    "mace",
    "quarterstaff",
    "sickle",
    "spear",
    "shortsword",
];

/// Conditions that include Incapacitated, which switches Aura of Protection off.
const INCAPACITATING: &[&str] = &[
    "Incapacitated",
    "Paralyzed",
    "Petrified",
    "Stunned",
    "Unconscious",
];

fn modifier(score: i32) -> i32 {
    rules::ability_modifier(score)
}

impl Core {
    /// The feature as granted by `class`, if the character has it. The class
    /// matters: Barbarian, Monk and the College of Dance each have their own
    /// "Unarmored Defense".
    fn passive(&self, class: &str, name: &str) -> Option<Passive> {
        let wanted = |class_name: &str, feature: &str| {
            class_name.eq_ignore_ascii_case(class) && feature.eq_ignore_ascii_case(name)
        };
        let passive = |class_level: i32, entries: &Option<Vec<serde_json::Value>>| Passive {
            class_level,
            text: entries
                .as_deref()
                .map(json_array_to_text)
                .unwrap_or_default(),
        };
        if self.char_class_sections.is_empty() {
            let level = self.character_level();
            let class = self
                .char_class_features
                .iter()
                .find(|f| wanted(&f.class_name, &f.name))
                .map(|f| passive(level, &f.entries));
            return class.or_else(|| {
                self.char_subclass_features
                    .iter()
                    .find(|f| wanted(&f.class_name, &f.name))
                    .map(|f| passive(level, &f.entries))
            });
        }
        self.char_class_sections
            .iter()
            .filter(|s| s.class_name.eq_ignore_ascii_case(class))
            .find_map(|s| {
                let own = s.features.iter().find(|f| wanted(class, &f.name));
                let subclass = s.subclass_features.iter().find(|f| wanted(class, &f.name));
                own.map(|f| &f.entries)
                    .or(subclass.map(|f| &f.entries))
                    .map(|entries| passive(s.class_level, entries))
            })
    }

    fn has_passive(&self, class: &str, name: &str) -> bool {
        self.passive(class, name).is_some()
    }

    fn feat(&self, name: &str) -> Option<&Feat> {
        self.char_feats
            .iter()
            .filter_map(|cf| self.all_feats.iter().find(|f| f.id == cf.feat_id))
            .find(|f| f.name.eq_ignore_ascii_case(name))
    }

    fn has_feat(&self, name: &str) -> bool {
        self.feat(name).is_some()
    }

    fn character_level(&self) -> i32 {
        self.active_total_level.unwrap_or_else(|| {
            self.active_character
                .as_ref()
                .map_or(1, |c| rules::level_from_xp(c.experience_pts))
        })
    }

    fn proficiency_bonus(&self) -> i32 {
        self.active_proficiency_bonus
            .unwrap_or_else(|| rules::proficiency_bonus(self.character_level()))
    }

    pub(crate) fn worn(&self) -> Worn {
        let mut worn = Worn::default();
        for inv in self.char_inventory.iter().filter(|i| i.is_equipped) {
            let item = self.all_items.iter().find(|i| i.id == inv.item_id);
            match parse_property_code(item.and_then(|i| i.item_type.as_deref()).unwrap_or("")) {
                "LA" | "MA" => worn.armor = true,
                "HA" => {
                    worn.armor = true;
                    worn.heavy = true;
                }
                "S" => worn.shield = true,
                _ => {}
            }
        }
        worn
    }

    // ── Armor Class ────────────────────────────────────────────────────────

    /// AC without armor, before the shield's bonus. `ability_mod` is Dexterity
    /// or what replaces it. Formulas do not add up, so the best one counts.
    pub(crate) fn unarmored_ac(&self, ability_mod: i32, shield: bool) -> i32 {
        let base = 10 + ability_mod;
        let Some(c) = &self.active_character else {
            return base;
        };
        let mut options = vec![base];
        if self.has_passive("Barbarian", "Unarmored Defense") {
            options.push(base + modifier(c.constitution));
        }
        if !shield && self.has_passive("Monk", "Unarmored Defense") {
            options.push(base + modifier(c.wisdom));
        }
        // College of Dance.
        if !shield && self.has_passive("Bard", "Unarmored Defense") {
            options.push(base + modifier(c.charisma));
        }
        if let Some(resilience) = self.passive("Sorcerer", "Draconic Resilience") {
            // 2014: 13 + DEX. 2024: 10 + DEX + CHA.
            options.push(if resilience.text.contains("13 +") {
                13 + ability_mod
            } else {
                base + modifier(c.charisma)
            });
        }
        options.into_iter().max().unwrap_or(base)
    }

    /// Bonus to AC while wearing armor, from the Defense fighting style.
    pub(crate) fn armored_ac_bonus(&self) -> i32 {
        i32::from(self.has_feat("Defense"))
    }

    // ── Speed and initiative ───────────────────────────────────────────────

    /// Walking speed with Exhaustion taken off. This is what the sheet shows.
    pub fn speed(&self) -> i32 {
        let base = self.base_speed();
        let level = self.exhaustion;
        if level <= 0 {
            base
        } else if self.sheet_uses_2024_rules() {
            (base - 5 * level).max(0)
        } else if level >= 5 {
            0
        } else if level >= 2 {
            base / 2
        } else {
            base
        }
    }

    /// Walking speed: species plus class features and feats, before Exhaustion.
    /// Exports keep this number.
    pub fn base_speed(&self) -> i32 {
        let worn = self.worn();
        let mut speed = self.race_speed();
        if !worn.heavy {
            if self.has_passive("Barbarian", "Fast Movement") {
                speed += 10;
            }
            if let Some(roving) = self.passive("Ranger", "Roving") {
                // Tasha's version gives 5 feet, the 2024 class 10.
                speed += if roving.text.contains("by 5") { 5 } else { 10 };
            }
        }
        if !worn.armor
            && !worn.shield
            && let Some(monk) = self.passive("Monk", "Unarmored Movement")
        {
            speed += match monk.class_level {
                18.. => 30,
                14.. => 25,
                10.. => 20,
                6.. => 15,
                _ => 10,
            };
        }
        // Oath of Glory; the 2014 feature has the same bonus.
        if self.has_passive("Paladin", "Aura of Alacrity") {
            speed += 10;
        }
        if self.has_feat("Speedy") || self.has_feat("Mobile") {
            speed += 10;
        }
        speed
    }

    pub fn initiative(&self) -> Initiative {
        let Some(c) = &self.active_character else {
            return Initiative {
                modifier: 0,
                advantage: false,
            };
        };
        let mut total = modifier(c.dexterity);
        // Alert adds 5 in 2014 and the proficiency bonus in 2024.
        let alert_2014 = self
            .feat("Alert")
            .map(|f| f.source_slug.as_deref() == Some("PHB"));
        match alert_2014 {
            Some(true) => total += 5,
            Some(false) => total += self.proficiency_bonus(),
            None => {}
        }
        // Gloom Stalker, Swashbuckler and War Magic add a second ability.
        for (class, feature, score) in [
            ("Ranger", "Dread Ambusher", c.wisdom),
            ("Rogue", "Rakish Audacity", c.charisma),
            ("Wizard", "Tactical Wit", c.intelligence),
        ] {
            if self.has_passive(class, feature) {
                total += modifier(score);
            }
        }
        // Initiative is a Dexterity check without a skill, so the 2024 Jack of
        // All Trades does not cover it and the 2014 one does.
        if alert_2014 != Some(false) {
            total += self.half_proficiency("dex", false);
        }

        let has = |class, name, needle: &str| {
            self.passive(class, name)
                .is_some_and(|f| f.text.contains(needle))
        };
        Initiative {
            modifier: total,
            advantage: self.has_passive("Barbarian", "Feral Instinct")
                // The 2014 features of these names do something else.
                || has("Fighter", "Remarkable Athlete", "Initiative")
                || has("Rogue", "Assassinate", "Initiative"),
        }
    }

    // ── Exhaustion ─────────────────────────────────────────────────────────

    /// Whether the character plays by the 2024 rules, which change Exhaustion
    /// and more. The primary class decides: its source is the 2024 book.
    pub fn sheet_uses_2024_rules(&self) -> bool {
        self.primary_class()
            .is_some_and(|class| class.source_slug.eq_ignore_ascii_case("XPHB"))
    }

    /// The penalty of the Exhaustion level on every d20 roll in the 2024 rules,
    /// as a negative number. 0 in the other rules and without Exhaustion.
    pub fn exhaustion_d20_penalty(&self) -> i32 {
        if self.exhaustion > 0 && self.sheet_uses_2024_rules() {
            -2 * self.exhaustion
        } else {
            0
        }
    }

    /// What the current Exhaustion level does, in short, for the conditions
    /// list. Empty without Exhaustion.
    pub fn exhaustion_effects(&self) -> String {
        let level = self.exhaustion;
        if level <= 0 {
            return String::new();
        }
        let mut parts: Vec<String> = Vec::new();
        if self.sheet_uses_2024_rules() {
            parts.push(format!("d20 {}", self.exhaustion_d20_penalty()));
            parts.push(format!("speed -{} ft", 5 * level));
        } else {
            if level >= 3 {
                parts.push("disadvantage on all d20 rolls".into());
            } else {
                parts.push("disadvantage on checks".into());
            }
            if (2..=4).contains(&level) {
                parts.push("speed halved".into());
            } else if level >= 5 {
                parts.push("speed 0".into());
            }
            if level >= 4 {
                parts.push("max HP halved".into());
            }
        }
        if level >= 6 {
            parts.push("death".into());
        }
        parts.join(", ")
    }

    // ── Checks and saves ───────────────────────────────────────────────────

    /// Part of the proficiency bonus added to a check that has none.
    /// `with_skill` is false for initiative.
    fn half_proficiency(&self, ability: &str, with_skill: bool) -> i32 {
        let bonus = self.proficiency_bonus();
        let jack = self
            .passive("Bard", "Jack of All Trades")
            .is_some_and(|f| with_skill || !f.text.contains("skill proficiency"));
        let athlete = ["str", "dex", "con"]
            .iter()
            .any(|a| a.eq_ignore_ascii_case(ability))
            && self
                .passive("Fighter", "Remarkable Athlete")
                .is_some_and(|f| f.text.contains("half your proficiency"));
        if athlete {
            (bonus + 1) / 2
        } else if jack {
            bonus / 2
        } else {
            0
        }
    }

    /// (proficient, expertise, total modifier) of a skill check.
    pub fn skill_check(&self, c: &Character, skill: &str, ability: &str) -> (bool, bool, i32) {
        let (proficient, expert, total) = c.get_skill_modifier(
            skill,
            ability,
            &self.char_proficiencies,
            &self.char_chosen_skills,
            &self.char_expertise_skills,
            self.character_level(),
        );
        let extra = if proficient || expert {
            0
        } else {
            self.half_proficiency(ability, true)
        };
        (proficient, expert, total + extra)
    }

    /// Saving throw proficiencies: the primary class plus later features.
    fn save_proficiencies(&self) -> Vec<String> {
        let mut saves = self
            .primary_class()
            .and_then(|c| c.proficiency_saves.clone())
            .unwrap_or_default();
        let mut add = |abilities: &[&str]| saves.extend(abilities.iter().map(|a| a.to_string()));
        if self.has_passive("Monk", "Disciplined Survivor")
            || self.has_passive("Monk", "Diamond Soul")
        {
            add(&["str", "dex", "con", "int", "wis", "cha"]);
        }
        if let Some(mind) = self.passive("Rogue", "Slippery Mind") {
            add(&["wis"]);
            // The 2024 version adds Charisma.
            if mind.text.contains("Charisma") {
                add(&["cha"]);
            }
        }
        if self.has_passive("Ranger", "Iron Mind") {
            add(&["wis"]);
        }
        saves
    }

    /// (proficient, expertise, total modifier) of a saving throw.
    pub fn saving_throw(&self, c: &Character, ability: &str) -> (bool, bool, i32) {
        let (proficient, expert, total) = c.get_saving_throw_modifier(
            ability,
            &self.char_proficiencies,
            &self.save_proficiencies(),
            self.character_level(),
        );
        let incapacitated = self
            .conditions
            .iter()
            .any(|c| INCAPACITATING.iter().any(|i| i.eq_ignore_ascii_case(c)));
        let aura = if !incapacitated && self.has_passive("Paladin", "Aura of Protection") {
            modifier(c.charisma).max(1)
        } else {
            0
        };
        (proficient, expert, total + aura)
    }

    // ── Martial arts ───────────────────────────────────────────────────────

    /// Faces of the Martial Arts die while it can be used: no armor, no shield.
    fn martial_arts_die(&self) -> Option<i32> {
        let worn = self.worn();
        if worn.armor || worn.shield {
            return None;
        }
        let arts = self.passive("Monk", "Martial Arts")?;
        let step = match arts.class_level {
            17.. => 3,
            11.. => 2,
            5.. => 1,
            _ => 0,
        };
        // 2014 starts at d4 and 2024 at d6. Only the 2014 text names the die.
        let first = if arts.text.contains("d4") { 4 } else { 6 };
        Some(first + 2 * step)
    }

    /// The Martial Arts die for a weapon, or `None` if it is not a monk weapon.
    /// Monk weapons may also use Dexterity.
    pub(crate) fn monk_weapon_die(&self, item: &Item) -> Option<i32> {
        let die = self.martial_arts_die()?;
        let name = item.name.to_lowercase();
        let melee = parse_property_code(item.item_type.as_deref().unwrap_or("")) == "M";
        let light = item
            .properties
            .iter()
            .flatten()
            .any(|p| parse_property_code(p) == "L");
        // The 2024 class adds martial weapons with Light, such as the Scimitar.
        let scimitar = light && name.contains("scimitar") && !self.has_2014_martial_arts();
        // "greatclub" contains "club" but has two hands.
        let simple = !name.contains("greatclub") && MONK_WEAPONS.iter().any(|w| name.contains(w));
        (melee && (simple || scimitar)).then_some(die)
    }

    fn has_2014_martial_arts(&self) -> bool {
        self.passive("Monk", "Martial Arts")
            .is_some_and(|f| f.text.contains("d4"))
    }

    /// Attack modifier and damage of an Unarmed Strike.
    pub(crate) fn unarmed_strike(&self, str_mod: i32, dex_mod: i32) -> (i32, String) {
        let with_die = |die: i32| {
            let ability = str_mod.max(dex_mod);
            let bonus = match ability {
                0 => String::new(),
                m => format!("{m:+}"),
            };
            (ability, format!("1d{die}{bonus} Bludgeoning"))
        };
        match self.martial_arts_die() {
            Some(die) => with_die(die),
            None => (str_mod, format!("{} Bludgeoning", (1 + str_mod).max(0))),
        }
    }

    /// Bonus to ranged weapon attack rolls from the Archery fighting style.
    pub(crate) fn ranged_attack_bonus(&self) -> i32 {
        if self.has_feat("Archery") { 2 } else { 0 }
    }

    /// Bonus to melee weapon damage from the Dueling fighting style: +2 when
    /// the character holds exactly one melee weapon, not Two-Handed, in one
    /// hand. A shield does not stop it.
    pub(crate) fn dueling_damage_bonus(&self) -> i32 {
        if !self.has_feat("Dueling") {
            return 0;
        }
        let mut weapons = self
            .char_inventory
            .iter()
            .filter(|i| i.is_equipped)
            .filter_map(|inv| {
                let item = self.all_items.iter().find(|i| i.id == inv.item_id)?;
                let kind = parse_property_code(item.item_type.as_deref().unwrap_or(""));
                matches!(kind, "M" | "R").then_some((item, kind))
            });
        let Some((weapon, kind)) = weapons.next() else {
            return 0;
        };
        if weapons.next().is_some() || kind != "M" {
            return 0;
        }
        let has_two_handed = weapon
            .properties
            .iter()
            .flatten()
            .any(|p| parse_property_code(p) == "2H");
        if has_two_handed { 0 } else { 2 }
    }
}

/// The weapon's damage with its die replaced when the Martial Arts die is bigger.
pub(crate) fn with_martial_die(damage: String, die: i32) -> String {
    let Some(rest) = damage.strip_prefix("1d") else {
        return damage;
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    match rest[..digits].parse::<i32>() {
        Ok(own) if own < die => format!("1d{die}{}", &rest[digits..]),
        _ => damage,
    }
}
