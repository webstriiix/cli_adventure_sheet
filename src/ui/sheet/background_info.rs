//! Background tab: what the background grants, its story, and the character's
//! own traits from the notes.

use ratatui::{Frame, layout::Rect};

use super::info_page::InfoPage;
use crate::app::App;
use crate::models::compendium::Background;

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    if app.active_character.is_none() {
        return;
    }

    let mut page = InfoPage::new(area);

    page.section("Background");
    match app.background() {
        Some(background) => background_sections(app, background, &mut page),
        None => page.note("No background selected."),
    }

    page.section("Characteristics");
    let traits = app.characteristics();
    if traits.iter().all(|(label, _)| *label == "Size") {
        page.note(
            "Nothing yet. Add lines such as \"Alignment: Neutral Good\", \"Personality: ...\", \
             \"Ideal: ...\", \"Bond: ...\" or \"Flaw: ...\" in the Notes tab to show them here.",
        );
    }
    for (label, value) in traits {
        page.row(label, &value);
    }

    page.render(app, frame, area);
}

fn background_sections(app: &App, background: &Background, page: &mut InfoPage) {
    if background.source_slug.is_empty() {
        page.text(&background.name);
    } else {
        page.text(&format!("{} ({})", background.name, background.source_slug));
    }

    let description = background.description();
    if !description.is_empty() {
        page.section("Description");
        for paragraph in description {
            page.text(&paragraph);
        }
    }

    page.section("Grants");
    for (label, value) in app.background_grants(background) {
        page.row(&label, &value);
    }

    for (title, lines) in background.features() {
        page.section(&title);
        for line in lines {
            page.text(&line);
        }
    }
}
