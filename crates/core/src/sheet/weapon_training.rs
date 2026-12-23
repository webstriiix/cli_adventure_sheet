//! Whether the character adds the proficiency bonus with a weapon.
//!
//! The compendium does not say which weapons are Simple and which Martial, so
//! the lists of the Player's Handbook are kept here. A weapon on neither list
//! counts as proficient: a wrong penalty is worse than none.

use serde_json::Value;

use crate::Core;
use crate::models::compendium::{Class, Item};
use crate::utils::weapon_properties::parse_property_code;

const SIMPLE: &[&str] = &[
    "club",
    "dagger",
    "greatclub",
    "handaxe",
    "javelin",
    "light hammer",
    "mace",
    "quarterstaff",
    "sickle",
    "spear",
    "dart",
    "light crossbow",
    "shortbow",
    "sling",
];
const MARTIAL: &[&str] = &[
    "battleaxe",
    "flail",
    "glaive",
    "greataxe",
    "greatsword",
    "halberd",
    "lance",
    "longsword",
    "maul",
    "morningstar",
    "pike",
    "rapier",
    "scimitar",
    "shortsword",
    "trident",
    "warhammer",
    "war pick",
    "whip",
    "blowgun",
    "hand crossbow",
    "heavy crossbow",
    "longbow",
];

/// Lowercase words separated by single spaces, with one on each side.
fn words(text: &str) -> String {
    let lower = text.to_lowercase();
    let words: Vec<&str> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect();
    format!(" {} ", words.join(" "))
}

/// The plain weapon behind an item, e.g. "dagger" for a "+1 Dagger", and
/// whether it is Martial.
fn base_weapon(item: &Item) -> Option<(&'static str, bool)> {
    let name = words(&item.name);
    let find = |list: &[&'static str]| {
        let named = |w: &&&'static str| name.contains(&format!(" {w} "));
        list.iter().find(named).copied()
    };
    find(SIMPLE)
        .map(|w| (w, false))
        .or_else(|| find(MARTIAL).map(|w| (w, true)))
}

/// One entry of a class's weapon list: "simple", "martial", "rapier|phb",
/// "{@item dagger|phb|daggers}" or "Martial weapons that have the {@filter
/// Finesse or Light|...} property".
fn covers(entry: &str, weapon: &str, martial: bool, item: &Item) -> bool {
    let entry = words(entry);
    match entry.trim() {
        "simple" => return !martial,
        "martial" => return martial,
        _ => {}
    }
    if entry.contains(" martial weapons that have ") {
        let has = |code: &str| {
            let mut properties = item.properties.iter().flatten();
            properties.any(|p| parse_property_code(p) == code)
        };
        return martial
            && ((entry.contains(" finesse ") && has("F"))
                || (entry.contains(" light ") && has("L")));
    }
    entry.contains(&format!(" {weapon} "))
}

/// Weapon entries of a class: all of them for the first class, and the reduced
/// list for one taken later.
fn class_entries(class: &Class, is_primary: bool) -> Vec<&str> {
    if is_primary {
        let entries = class.weapon_proficiencies.iter().flatten();
        return entries.map(String::as_str).collect();
    }
    class
        .multiclass_requirements
        .as_ref()
        .and_then(|r| r.pointer("/proficienciesGained/weapons"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

impl Core {
    pub(crate) fn is_weapon_proficient(&self, item: &Item) -> bool {
        let Some((weapon, martial)) = base_weapon(item) else {
            return true;
        };
        let classes = self.classes_taken();
        // Without class data there is nothing to compare with.
        if classes
            .iter()
            .all(|(c, _)| c.weapon_proficiencies.is_none())
        {
            return true;
        }
        let from_class = classes
            .into_iter()
            .flat_map(|(class, is_primary)| class_entries(class, is_primary))
            .any(|entry| covers(entry, weapon, martial, item));
        let stored = self
            .char_proficiencies
            .iter()
            .filter(|p| p.category == "weapon")
            .any(|p| covers(&p.name, weapon, martial, item));
        from_class || stored || self.feature_trains_weapon(weapon, martial)
    }

    /// Features, traits and feats only grant weapons in their rules text, such
    /// as "you gain proficiency with Martial weapons".
    fn feature_trains_weapon(&self, weapon: &str, martial: bool) -> bool {
        let group = if martial {
            " martial weapons "
        } else {
            " simple weapons "
        };
        self.rules_texts().iter().any(|text| {
            text.split(['.', '\n'])
                .map(words)
                .filter(|s| s.contains(" proficiency with ") || s.contains(" proficient with "))
                .any(|s| s.contains(group) || s.contains(&format!(" {weapon}")))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn weapon(name: &str, properties: &[&str]) -> Item {
        serde_json::from_value(json!({
            "id": 1, "name": name, "source_id": 1, "type": "M|XPHB", "properties": properties,
        }))
        .unwrap()
    }

    /// A character with one class that has these weapon proficiencies.
    fn app(weapons: Value) -> Core {
        crate::test_env::ensure();
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut core = Core::new(crate::client::ApiClient::new(), rt.handle().clone());
        core.classes = vec![
            serde_json::from_value(json!({
                "id": 9, "name": "Warlock", "source_slug": "XPHB", "hit_die": 8,
                "skill_choices": null, "starting_equipment": null,
                "weapon_proficiencies": weapons,
            }))
            .unwrap(),
        ];
        core.active_class_id = 9;
        core
    }

    #[test]
    fn simple_weapons_do_not_cover_martial_ones() {
        let core = app(json!(["simple"]));
        for (name, expected) in [
            ("Dagger", true),
            ("+1 Dagger", true),
            ("Greatclub", true),
            ("Shortsword", false),
            ("+2 Longsword", false),
            // Not on either list.
            ("Flame Tongue", true),
        ] {
            assert_eq!(
                core.is_weapon_proficient(&weapon(name, &[])),
                expected,
                "{name}"
            );
        }
    }

    #[test]
    fn named_weapons_and_properties_are_understood() {
        let bard = app(json!(["simple", "{@item shortsword|phb|shortswords}"]));
        assert!(bard.is_weapon_proficient(&weapon("Shortsword", &[])));
        assert!(!bard.is_weapon_proficient(&weapon("Rapier", &["F|XPHB"])));

        let rogue = app(json!([
            "simple",
            "Martial weapons that have {@filter Finesse or Light|items|type=martial weapon|property=finesse;light}"
        ]));
        assert!(rogue.is_weapon_proficient(&weapon("Rapier", &["F|XPHB"])));
        assert!(!rogue.is_weapon_proficient(&weapon("Maul", &["H|XPHB"])));
    }

    #[test]
    fn stored_proficiencies_and_features_count_too() {
        let mut core = app(json!(["simple"]));
        core.char_proficiencies = vec![
            serde_json::from_value(json!({
                "id": 1, "character_id": uuid::Uuid::nil(), "category": "weapon",
                "name": "rapier", "proficiency_type": "proficiency", "source": "manual",
            }))
            .unwrap(),
        ];
        assert!(core.is_weapon_proficient(&weapon("Rapier", &[])));
        assert!(!core.is_weapon_proficient(&weapon("Maul", &[])));

        // A pact weapon is one bonded weapon, not every Martial weapon.
        let trait_text = |text: &str| vec![("Training".to_string(), text.to_string())];
        core.char_race_traits = trait_text(
            "You can conjure a Simple or Martial Melee weapon. You have proficiency with the weapon.",
        );
        assert!(!core.is_weapon_proficient(&weapon("Maul", &[])));
        core.char_race_traits = trait_text("You gain proficiency with Martial weapons.");
        assert!(core.is_weapon_proficient(&weapon("Maul", &[])));
    }
}
