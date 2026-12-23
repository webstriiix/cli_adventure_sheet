//! The Prof. & Training tab: what the character is trained in, grouped by kind
//! and by what granted it. Saving throws and skills are in `class_passives`.

use crate::Core;
use crate::models::compendium::Class;
use crate::utils::proficiency::{Granted, armor_name, granted, names_in, title_case, weapon_name};
use crate::utils::weapon_mastery::get_mastery_property;

/// (source, what it grants) rows, without repeats across sources.
pub type SourcedRows = Vec<(String, Vec<String>)>;

pub struct Training {
    pub armor: SourcedRows,
    pub weapons: SourcedRows,
    /// Weapons with their mastery, such as "Dagger (Nick)".
    pub masteries: Vec<String>,
    pub tools: SourcedRows,
    /// (source, choice) for tools the player has not picked yet.
    pub open_tool_choices: Vec<(String, String)>,
    pub languages: Vec<String>,
}

impl Core {
    pub fn training(&self) -> Training {
        let masteries = self
            .char_weapon_masteries
            .iter()
            .map(|weapon| match get_mastery_property(weapon) {
                "—" => weapon.clone(),
                property => format!("{weapon} ({property})"),
            })
            .collect();
        let mut languages = self
            .active_character
            .as_ref()
            .and_then(|c| c.languages.clone())
            .unwrap_or_default();
        // Every character speaks Common; older characters did not store it.
        if !languages.iter().any(|l| l.eq_ignore_ascii_case("common")) {
            languages.insert(0, "Common".to_string());
        }
        let (tools, open_tool_choices) = tool_rows(self);
        Training {
            armor: armor_rows(self),
            weapons: weapon_rows(self),
            masteries,
            tools,
            open_tool_choices,
            languages,
        }
    }
}

/// Add what `source` grants, leaving out what an earlier source granted.
fn push_new(rows: &mut SourcedRows, source: &str, items: Vec<String>) {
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

/// Proficiencies saved on the character itself: picks, and grants the
/// compendium does not describe.
fn push_stored(core: &Core, category: &str, name: fn(&str) -> String, rows: &mut SourcedRows) {
    for prof in &core.char_proficiencies {
        if prof.category != category {
            continue;
        }
        let source = match prof.source.as_deref() {
            Some("background") => "Background",
            Some("species") => &core.char_race_name,
            Some("class") => "Class",
            Some("feat") => "Feat",
            _ => "Other",
        };
        push_new(rows, source, vec![name(&prof.name)]);
    }
}

fn armor_rows(core: &Core) -> SourcedRows {
    let mut rows = SourcedRows::new();
    for (class, is_primary) in core.classes_taken() {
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
    push_stored(core, "armor", armor_name, &mut rows);
    rows
}

fn weapon_rows(core: &Core) -> SourcedRows {
    let mut rows = SourcedRows::new();
    for (class, is_primary) in core.classes_taken() {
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
    push_stored(core, "weapon", weapon_name, &mut rows);
    rows
}

/// Tool proficiencies, and the choices that are still open per source.
fn tool_rows(core: &Core) -> (SourcedRows, Vec<(String, String)>) {
    let mut grants: Vec<(&str, String, Granted)> = Vec::new();
    for (class, is_primary) in core.classes_taken() {
        let tools = if is_primary {
            class.tool_proficiencies.as_ref()
        } else {
            multiclass_gain(class, "tools")
        };
        let entries = tools.and_then(|t| t.as_array()).map_or(&[][..], |t| t);
        grants.push(("class", class.name.clone(), granted(entries)));
    }
    if let Some(background) = core.background() {
        let entries = background.tool_proficiencies.as_deref().unwrap_or_default();
        grants.push(("background", "Background".to_string(), granted(entries)));
    }

    let stored: Vec<_> = core
        .char_proficiencies
        .iter()
        .filter(|p| p.category == "tool")
        .collect();

    let mut rows = SourcedRows::new();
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
    push_stored(core, "tool", title_case, &mut rows);
    (rows, choices)
}
