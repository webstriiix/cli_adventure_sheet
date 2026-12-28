//! Prof. & Training tab: everything the character is trained in, grouped by
//! kind and by what granted it.

use ratatui::{Frame, layout::Rect};

use super::info_page::InfoPage;
use crate::app::App;
use crate::models::rules::SKILLS;
use crate::models::rules::{ability_full_name, format_modifier};
use adventure_sheet_core::sheet::training::Rows;

const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];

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
    rows(&mut page, app.armor_training());

    page.section("Weapons");
    rows(&mut page, app.weapon_training());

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
    let (tools, choices) = app.tool_training();
    let nothing_chosen = !choices.is_empty() && tools.is_empty();
    if !nothing_chosen {
        rows(&mut page, tools);
    }
    for (source, choice) in choices {
        page.note(&format!("{source}: choose {choice}"));
    }

    page.section("Languages");
    page.text(&app.languages().join(", "));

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
