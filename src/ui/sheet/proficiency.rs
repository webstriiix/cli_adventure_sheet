//! Prof. & Training tab: everything the character is trained in, grouped by
//! kind and by what granted it.

use ratatui::{Frame, layout::Rect};

use super::info_page::InfoPage;
use crate::app::App;
use crate::models::compendium::Class;
use crate::models::rules::SKILLS;
use crate::models::rules::{ability_full_name, format_modifier};
use crate::utils::proficiency::{Granted, armor_name, granted, names_in, title_case, weapon_name};

const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

/// (source, what it grants) rows, without repeats across sources.
type Rows = Vec<(String, Vec<String>)>;

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let character = match &app.active_character {
        Some(c) => c,
        None => return,
    };

    // Total level from the sheet response; the proficiency bonus comes with
    // it, and falls back to the level when the sheet did not carry one.
    let level = app
        .active_total_level
        .unwrap_or_else(|| crate::models::rules::level_from_xp(character.experience_pts));
    let prof_bonus = app
        .active_proficiency_bonus
        .unwrap_or_else(|| crate::models::rules::proficiency_bonus(level));

    let mut page = InfoPage::new(area);

    page.section("Proficiency Bonus");
    page.text(&format!("{} (Level {level})", format_modifier(prof_bonus)));

    page.section("Saving Throws");
    let saves: Vec<String> = ABILITIES
        .iter()
        .filter_map(|ability| {
            let (proficient, expert, total) = app.saving_throw(character, ability);
            (proficient || expert).then(|| trained(ability_full_name(ability), total, expert))
        })
        .collect();
    list(&mut page, &saves);

    page.section("Skills");
    let skills: Vec<String> = SKILLS
        .iter()
        .filter_map(|(skill, ability, _)| {
            let (proficient, expert, total) = app.skill_check(character, skill, ability);
            (proficient || expert).then(|| trained(skill, total, expert))
        })
        .collect();
    list(&mut page, &skills);

    page.section("Armor");
    rows(&mut page, armor_rows(app));

    page.section("Weapons");
    rows(&mut page, weapon_rows(app));

    page.section("Weapon Mastery");
    let masteries: Vec<String> = app
        .char_weapon_masteries
        .iter()
        .map(|weapon| {
            let property = crate::utils::weapon_mastery::get_mastery_property(weapon);
            if property == "—" {
                weapon.clone()
            } else {
                format!("{weapon} ({property})")
            }
        })
        .collect();
    list(&mut page, &masteries);

    page.section("Tools");
    let (tools, choices) = tool_rows(app);
    let nothing_chosen = !choices.is_empty() && tools.is_empty();
    if !nothing_chosen {
        rows(&mut page, tools);
    }
    for (source, choice) in choices {
        page.note(&format!("{source}: choose {choice}"));
    }

    page.section("Languages");
    let mut languages = character.languages.clone().unwrap_or_default();
    // Every character speaks Common; older characters did not store it.
    if !languages.iter().any(|l| l.eq_ignore_ascii_case("common")) {
        languages.insert(0, "Common".to_string());
    }
    page.text(&languages.join(", "));

    page.render(app, frame, area);
}

/// "◆ Arcana +11" with expertise, "● Insight +5" without, as in the Skills tab.
fn trained(name: &str, total: i32, expert: bool) -> String {
    let mark = if expert { "◆" } else { "●" };
    // Non-breaking spaces keep the mark, name and number on one line.
    format!("{mark} {name} {}", format_modifier(total)).replace(' ', "\u{a0}")
}

fn list(page: &mut InfoPage, items: &[String]) {
    if items.is_empty() {
        page.note("None");
    } else {
        page.text(&items.join(", "));
    }
}

fn rows(page: &mut InfoPage, rows: Rows) {
    if rows.is_empty() {
        page.note("None");
    }
    for (source, items) in rows {
        page.row(&source, &items.join(", "));
    }
}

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

/// Proficiencies saved on the character itself: picks, and grants the
/// compendium does not describe.
fn push_stored(app: &App, category: &str, name: fn(&str) -> String, rows: &mut Rows) {
    for prof in &app.char_proficiencies {
        if prof.category != category {
            continue;
        }
        let source = match prof.source.as_deref() {
            Some("background") => "Background",
            Some("species") => &app.char_race_name,
            Some("class") => "Class",
            Some("feat") => "Feat",
            _ => "Other",
        };
        push_new(rows, source, vec![name(&prof.name)]);
    }
}

fn armor_rows(app: &App) -> Rows {
    let mut rows = Rows::new();
    for (class, is_primary) in app.classes_taken() {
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
    push_stored(app, "armor", armor_name, &mut rows);
    rows
}

fn weapon_rows(app: &App) -> Rows {
    let mut rows = Rows::new();
    for (class, is_primary) in app.classes_taken() {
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
    push_stored(app, "weapon", weapon_name, &mut rows);
    rows
}

/// Tool proficiencies, and the choices that are still open per source.
fn tool_rows(app: &App) -> (Rows, Vec<(String, String)>) {
    let mut grants: Vec<(&str, String, Granted)> = Vec::new();
    for (class, is_primary) in app.classes_taken() {
        let tools = if is_primary {
            class.tool_proficiencies.as_ref()
        } else {
            multiclass_gain(class, "tools")
        };
        let entries = tools.and_then(|t| t.as_array()).map_or(&[][..], |t| t);
        grants.push(("class", class.name.clone(), granted(entries)));
    }
    if let Some(background) = app.background() {
        let entries = background.tool_proficiencies.as_deref().unwrap_or_default();
        grants.push(("background", "Background".to_string(), granted(entries)));
    }

    let stored: Vec<_> = app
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
    push_stored(app, "tool", title_case, &mut rows);
    (rows, choices)
}
