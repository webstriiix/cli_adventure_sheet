//! What the character is trained in, by what granted it.

use crate::Core;
use crate::models::compendium::Class;
use crate::utils::proficiency::{Granted, armor_name, granted, names_in, title_case, weapon_name};

/// (source, what it grants) rows, without repeats across sources.
pub type Rows = Vec<(String, Vec<String>)>;

/// Add what `source` grants, leaving out what an earlier source granted.
fn push_new(rows: &mut Rows, source: &str, items: Vec<String>) {
    for item in items {
        let known = rows
            .iter()
            .flat_map(|(_, known)| known)
            .any(|known| known.eq_ignore_ascii_case(&item));
        if known {
            continue;
        }
        match rows.iter_mut().find(|(name, _)| name == source) {
            Some((_, known)) => known.push(item),
            None => rows.push((source.to_string(), vec![item])),
        }
    }
}

/// The reduced list a class grants when it was taken as a second class.
fn multiclass_gain<'a>(class: &'a Class, kind: &str) -> Option<&'a serde_json::Value> {
    class
        .multiclass_requirements
        .as_ref()?
        .get("proficienciesGained")?
        .get(kind)
}

impl Core {
    /// Proficiencies saved on the character itself: picks, and grants the
    /// compendium does not describe.
    fn push_stored(&self, category: &str, name: fn(&str) -> String, rows: &mut Rows) {
        for prof in &self.char_proficiencies {
            if prof.category != category {
                continue;
            }
            let source = match prof.source.as_deref() {
                Some("background") => "Background",
                Some("species") => &self.char_race_name,
                Some("class") => "Class",
                Some("feat") => "Feat",
                _ => "Other",
            };
            push_new(rows, source, vec![name(&prof.name)]);
        }
    }

    pub fn armor_training(&self) -> Rows {
        let mut rows = Rows::new();
        for (class, is_primary) in self.classes_taken() {
            let items = if is_primary {
                class
                    .armor_proficiencies
                    .iter()
                    .flatten()
                    .map(|a| armor_name(a))
                    .collect()
            } else {
                names_in(multiclass_gain(class, "armor"), armor_name)
            };
            push_new(&mut rows, &class.name, items);
        }
        self.push_stored("armor", armor_name, &mut rows);
        rows
    }

    pub fn weapon_training(&self) -> Rows {
        let mut rows = Rows::new();
        for (class, is_primary) in self.classes_taken() {
            let items = if is_primary {
                class
                    .weapon_proficiencies
                    .iter()
                    .flatten()
                    .map(|w| weapon_name(w))
                    .collect()
            } else {
                names_in(multiclass_gain(class, "weapons"), weapon_name)
            };
            push_new(&mut rows, &class.name, items);
        }
        self.push_stored("weapon", weapon_name, &mut rows);
        rows
    }

    /// Tool proficiencies, and the choices that are still open per source.
    pub fn tool_training(&self) -> (Rows, Vec<(String, String)>) {
        let mut grants: Vec<(&str, String, Granted)> = Vec::new();
        for (class, is_primary) in self.classes_taken() {
            let tools = if is_primary {
                class.tool_proficiencies.as_ref()
            } else {
                multiclass_gain(class, "tools")
            };
            let entries = tools.and_then(|t| t.as_array()).map_or(&[][..], |t| t);
            grants.push(("class", class.name.clone(), granted(entries)));
        }
        if let Some(background) = self.background() {
            let entries = background.tool_proficiencies.as_deref().unwrap_or_default();
            grants.push(("background", "Background".to_string(), granted(entries)));
        }

        let stored: Vec<_> = self
            .char_proficiencies
            .iter()
            .filter(|p| p.category == "tool")
            .collect();

        let mut rows = Rows::new();
        let mut choices = Vec::new();
        for (kind, label, grant) in grants {
            let fixed = grant.fixed;
            // Picks are stored on the character, so once one is there that did
            // not come fixed with another source the choice counts as made.
            let picked = stored.iter().any(|p| {
                matches!(p.source.as_deref(), None | Some("manual"))
                    || (p.source.as_deref() == Some(kind)
                        && !fixed.iter().any(|f| f.eq_ignore_ascii_case(&p.name)))
            });
            if !picked {
                choices.extend(grant.choices.into_iter().map(|c| (label.clone(), c)));
            }
            push_new(&mut rows, &label, fixed);
        }
        self.push_stored("tool", title_case, &mut rows);
        (rows, choices)
    }

    /// Every character speaks Common; older characters did not store it.
    pub fn languages(&self) -> Vec<String> {
        let character = self.active_character.as_ref();
        let mut languages = character
            .and_then(|c| c.languages.clone())
            .unwrap_or_default();
        if !languages.iter().any(|l| l.eq_ignore_ascii_case("common")) {
            languages.insert(0, "Common".to_string());
        }
        languages
    }

    /// Passive Perception, Insight and Investigation.
    pub fn passive_senses(&self) -> [i32; 3] {
        let Some(character) = &self.active_character else {
            return [10; 3];
        };
        let observant = self
            .char_feats
            .iter()
            .any(|f| self.feat_name(f.feat_id).eq_ignore_ascii_case("observant"));
        [
            ("perception", "wis", observant),
            ("insight", "wis", false),
            ("investigation", "int", observant),
        ]
        .map(|(skill, ability, better)| {
            10 + self.skill_check(character, skill, ability).2 + if better { 5 } else { 0 }
        })
    }
}
