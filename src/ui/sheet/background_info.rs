//! Background tab: what the background grants, its story, and the character's
//! own traits from the notes.

use ratatui::{Frame, layout::Rect};
use serde_json::Value as JsonValue;

use super::info_page::InfoPage;
use crate::app::App;
use crate::models::compendium::Background;
use crate::utils::{clean_5etools_markup, clean_entry_to_lines, proficiency::granted};

/// Labels the character builder and importer write into the notes.
const CHARACTERISTICS: [&str; 18] = [
    "Alignment",
    "Pronouns",
    "Gender",
    "Age",
    "Height",
    "Weight",
    "Eyes",
    "Skin",
    "Hair",
    "Size",
    "Faith",
    "Appearance",
    "Personality",
    "Personality Traits",
    "Ideal",
    "Bond",
    "Flaw",
    "Backstory",
];

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let character = match &app.active_character {
        Some(c) => c,
        None => return,
    };

    let mut page = InfoPage::new(area);

    page.section("Background");
    match app.background() {
        Some(background) => background_sections(app, background, &mut page),
        None => page.note("No background selected."),
    }

    page.section("Characteristics");
    let mut traits = characteristics(character.notes.as_deref().unwrap_or_default());
    // Species with one size have nothing to choose, so the notes skip it.
    if !traits.iter().any(|(label, _)| *label == "Size")
        && let Some(race) = app.races.iter().find(|r| Some(r.id) == character.race_id)
        && let [size] = race.size.as_slice()
    {
        traits.push(("Size", size_name(size)));
    }
    if traits.iter().all(|(label, _)| *label == "Size") {
        page.note(
            "Nothing yet. Add lines such as \"Alignment: Neutral Good\", \"Personality: ...\", \
             \"Ideal: ...\", \"Bond: ...\" or \"Flaw: ...\" in the Notes tab to show them here.",
        );
    }
    for (label, value) in traits {
        page.row(label, value);
    }

    page.render(app, frame, area);
}

fn background_sections(app: &App, background: &Background, page: &mut InfoPage) {
    if background.source_slug.is_empty() {
        page.text(&background.name);
    } else {
        page.text(&format!("{} ({})", background.name, background.source_slug));
    }

    let entries = background.entries.as_deref().unwrap_or_default();
    let intro = entries.iter().filter_map(JsonValue::as_str).next();
    if let Some(description) = background.fluff_text.as_deref().or(intro) {
        page.section("Description");
        for paragraph in description.lines() {
            page.text(&clean_5etools_markup(paragraph));
        }
    }

    page.section("Grants");
    for (label, value) in grants(app, background) {
        page.row(&label, &value);
    }

    for (title, lines) in features(entries) {
        page.section(&title);
        for line in lines {
            page.text(&line);
        }
    }
}

/// Skills, tools, equipment and so on, as the rulebook lists them. The
/// structured fields fill in whatever that list leaves out.
fn grants(app: &App, background: &Background) -> Vec<(String, String)> {
    let mut rows: Vec<(String, String)> = background
        .entries
        .iter()
        .flatten()
        .filter(|entry| entry["type"] == "list")
        .filter_map(|list| list["items"].as_array())
        .flatten()
        .filter_map(|item| {
            let name = clean_5etools_markup(item["name"].as_str()?);
            let value = clean_entry_to_lines(item.get("entry").or(item.get("entries"))?).join(" ");
            // The section and column already say what these are.
            let label = match name.trim_end_matches(':') {
                "Skill Proficiencies" | "Skill Proficiency" => "Skills",
                "Tool Proficiencies" | "Tool Proficiency" => "Tools",
                other => other,
            };
            Some((label.to_string(), value))
        })
        .collect();

    let mut add_missing = |label: &str, value: Vec<String>| {
        if !value.is_empty() && !rows.iter().any(|(known, _)| known == label) {
            rows.push((label.to_string(), value.join(", ")));
        }
    };
    let names = |entries: Option<&[JsonValue]>| {
        let grant = granted(entries.unwrap_or_default());
        [grant.fixed, grant.choices].concat()
    };
    add_missing(
        "Feat",
        background
            .granted_feat_id
            .map(|id| app.feat_name(id))
            .into_iter()
            .collect(),
    );
    add_missing("Skills", names(background.skill_proficiencies.as_deref()));
    add_missing("Tools", names(background.tool_proficiencies.as_deref()));
    add_missing(
        "Languages",
        names(
            background
                .language_proficiencies
                .as_ref()
                .and_then(|l| l.as_array())
                .map(Vec::as_slice),
        ),
    );
    if let Some(count) = background.language_count.filter(|&count| count > 0) {
        add_missing("Languages", vec![format!("{count} of your choice")]);
    }
    rows
}

/// Named rules text such as "Feature: Researcher". Sections with roll tables
/// (Suggested Characteristics, Specialty) only help while creating a
/// character, so they stay out of the sheet.
fn features(entries: &[JsonValue]) -> Vec<(String, Vec<String>)> {
    entries
        .iter()
        .filter_map(|entry| {
            let name = clean_5etools_markup(entry["name"].as_str()?);
            let body = entry["entries"].as_array()?;
            if name == "Suggested Characteristics" || body.iter().any(|e| e["type"] == "table") {
                return None;
            }
            Some((name, body.iter().flat_map(clean_entry_to_lines).collect()))
        })
        .collect()
}

/// Full name of a compendium size code ("M").
fn size_name(code: &str) -> &str {
    match code {
        "T" => "Tiny",
        "S" => "Small",
        "M" => "Medium",
        "L" => "Large",
        "H" => "Huge",
        "G" => "Gargantuan",
        other => other,
    }
}

/// `Label: value` lines in the notes, in the order they were written.
fn characteristics(notes: &str) -> Vec<(&'static str, &str)> {
    notes
        .lines()
        .filter_map(|line| {
            let (label, value) = line.split_once(':')?;
            let label = label.trim().trim_end_matches('s');
            let known = CHARACTERISTICS
                .iter()
                .find(|known| known.trim_end_matches('s').eq_ignore_ascii_case(label))?;
            let value = value.trim();
            (!value.is_empty()).then_some((*known, value))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characteristics_come_from_labelled_note_lines() {
        let notes = "[SKILLS:arcana]\nAlignment: Neutral Good\nBonds: My library: all of it\nFlaw:\nSession 3: met a dragon";
        assert_eq!(
            characteristics(notes),
            [
                ("Alignment", "Neutral Good"),
                ("Bond", "My library: all of it")
            ]
        );
    }
}
