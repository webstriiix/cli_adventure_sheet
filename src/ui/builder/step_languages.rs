use crate::app::App;
use crate::models::app_state::CharacterCreationStep;
use crate::theme;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};

const STANDARD_LANGUAGES: &[&str] = &[
    "Common Sign Language",
    "Draconic",
    "Dwarvish",
    "Elvish",
    "Giant",
    "Gnomish",
    "Goblin",
    "Halfling",
    "Orc",
];

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    // Layout
    let outer = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(0),
        Constraint::Length(2),
    ])
    .split(area);

    let body = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(outer[1]);

    // Check selection count. The required number comes from the selected
    // background's parsed language_proficiencies when present; otherwise it
    // falls back to the legacy `language_count`. Never invented.
    let required = required_language_count(app);
    let selected_count = app.builder.chosen_languages.len();
    let header = format!(
        " Choose {} Additional Language{} (Common is automatic) ({}/{}) ",
        required,
        if required == 1 { "" } else { "s" },
        selected_count,
        required
    );

    // Build language list items with checkboxes
    let items: Vec<ListItem> = STANDARD_LANGUAGES
        .iter()
        .map(|lang| {
            let is_selected = app.builder.chosen_languages.iter().any(|l| l == *lang);
            let prefix = if is_selected { "[X]" } else { "[ ]" };

            let style = if is_selected {
                Style::default()
                    .fg(theme::SUCCESS_COLOR)
                    .add_modifier(Modifier::BOLD)
            } else {
                theme::normal_text()
            };

            ListItem::new(Line::from(vec![
                Span::styled(format!("{} ", prefix), style),
                Span::styled(lang.to_string(), style),
            ]))
        })
        .collect();

    // Ensure list state is valid
    if items.is_empty() {
        app.builder.list_state.select(None);
    } else if app.builder.list_state.selected().is_none() {
        app.builder.list_state.select(Some(0));
    }

    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(header)
                .border_style(theme::section_title()),
        )
        .highlight_style(theme::list_highlight().add_modifier(Modifier::BOLD))
        .highlight_symbol(">> ");

    frame.render_stateful_widget(list, body[0], &mut app.builder.list_state);

    // Right panel: Info
    let mut info_lines = vec![Line::from("")];
    info_lines.push(Line::from(Span::styled(
        "Languages",
        Style::default()
            .add_modifier(Modifier::BOLD)
            .fg(theme::WARNING_COLOR),
    )));
    info_lines.push(Line::from(""));
    info_lines.push(Line::from(format!(
        "You gain proficiency in languages based on your race and background.\nYou must select exactly {required} language(s) from the list."
    )));
    info_lines.push(Line::from(""));
    info_lines.push(Line::from(
        "Common is always available and does not need to be selected.",
    ));
    info_lines.push(Line::from(""));

    // Single source of truth: `required` drives title, Info and Enter below.
    if selected_count < required {
        info_lines.push(Line::from(Span::styled(
            format!("You must select exactly {required} language(s)."),
            theme::error_text(),
        )));
    }

    if !app.status_msg.is_empty() {
        info_lines.push(Line::from(Span::styled(
            app.status_msg.clone(),
            theme::warning_text(),
        )));
    }

    let info_p = Paragraph::new(info_lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Info ")
                .border_style(theme::muted_text()),
        )
        .wrap(Wrap { trim: true });

    frame.render_widget(info_p, body[1]);

    // Footer
    let help = "Space toggle selection   Enter confirm   Esc back to Species";
    let help_p = Paragraph::new(help).style(theme::muted_text());
    frame.render_widget(help_p, outer[2]);
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc => {
            // Reset language selection when going back to Species step
            app.builder.chosen_languages.clear();
            app.builder.list_state.select(Some(0));
            app.builder.step = CharacterCreationStep::Species;
            app.status_msg.clear();
        }
        KeyCode::Up => {
            let cur = app.builder.list_state.selected().unwrap_or(0);
            let next = if cur > 0 {
                cur - 1
            } else {
                STANDARD_LANGUAGES.len().saturating_sub(1)
            };
            app.builder.list_state.select(Some(next));
        }
        KeyCode::Down => {
            let cur = app.builder.list_state.selected().unwrap_or(0);
            let next = if cur + 1 < STANDARD_LANGUAGES.len() {
                cur + 1
            } else {
                0
            };
            app.builder.list_state.select(Some(next));
        }
        KeyCode::Char(' ') => {
            app.status_msg.clear();
            if let Some(idx) = app.builder.list_state.selected()
                && let Some(lang) = STANDARD_LANGUAGES.get(idx)
            {
                let lang_str = lang.to_string();
                if app.builder.chosen_languages.iter().any(|l| l == &lang_str) {
                    app.builder.chosen_languages.retain(|l| l != &lang_str);
                } else if app.builder.chosen_languages.len() < required_language_count(app) {
                    app.builder.chosen_languages.push(lang_str);
                } else {
                    app.status_msg = format!(
                        "You have already selected {} languages.",
                        required_language_count(app)
                    );
                }
            }
        }
        KeyCode::Enter => {
            if app.builder.chosen_languages.len() == required_language_count(app) {
                app.status_msg.clear();
                app.builder.step = CharacterCreationStep::Abilities;
                app.builder.list_state.select(Some(0));
            } else {
                app.status_msg = format!(
                    "You must select exactly {} language(s).",
                    required_language_count(app)
                );
            }
        }
        _ => {}
    }
}

/// How many languages the player must choose.
///
/// Single source of truth for the title, the Info panel and Enter validation.
///
/// - XPHB (2024) origin: always exactly two, from the standard list, no matter
///   what the background reports (`book-xphb.json:4395`; XPHB backgrounds carry
///   no `languageProficiencies`).
/// - Legacy (2014) origin: the background's parsed `language_proficiencies`
///   (`anyStandard`), else the legacy `language_count` column.
///
/// Returns 0 when neither exists (nothing invented).
pub fn required_language_count(app: &App) -> usize {
    let bg = app
        .builder
        .bg_id
        .and_then(|id| app.backgrounds.iter().find(|b| b.id == id));
    let Some(bg) = bg else {
        return app.builder.language_count.max(0) as usize;
    };
    match crate::models::rules::LanguageRule::from_source_slug(&bg.source_slug) {
        crate::models::rules::LanguageRule::Xphb => crate::models::rules::XPHB_CHOOSABLE_LANGUAGES,
        crate::models::rules::LanguageRule::Legacy => legacy_language_count(app, bg),
    }
}

/// Legacy (2014) count: background data first, then the class-level fallback.
fn legacy_language_count(app: &App, bg: &crate::models::compendium::Background) -> usize {
    // Prefer the raw language_proficiencies blob when present.
    if let Some(raw) = &bg.language_proficiencies {
        let parsed = crate::models::compendium::parse_language_proficiencies(&Some(raw.clone()));
        if !parsed.is_empty() {
            return parsed.choice_count();
        }
    }
    // Fallback only: legacy count column.
    bg.language_count
        .unwrap_or(app.builder.language_count)
        .max(0) as usize
}

#[cfg(test)]
mod tests {
    use crate::models::compendium::Background;
    use crate::models::rules::{LanguageRule, XPHB_CHOOSABLE_LANGUAGES};

    fn bg(
        id: i32,
        slug: &str,
        lang_count: Option<i32>,
        prof: Option<serde_json::Value>,
    ) -> Background {
        Background {
            id,
            name: "Test".into(),
            source_id: 0,
            source_slug: slug.into(),
            skill_proficiencies: None,
            tool_proficiencies: None,
            language_count: lang_count,
            language_proficiencies: prof,
            starting_equipment: None,
            entries: None,
            grants_bonus_feat: false,
            granted_feat_id: None,
            ability_bonuses: None,
            image_url: None,
            fluff_text: None,
        }
    }

    /// Pure rule resolution: what the counter must produce per origin.
    #[test]
    fn xphb_origin_always_needs_two_languages() {
        // Real API shape for XPHB backgrounds: language_count 0, no blob.
        assert_eq!(LanguageRule::from_source_slug("XPHB"), LanguageRule::Xphb);
        assert_eq!(XPHB_CHOOSABLE_LANGUAGES, 2);
        // The rule must not be derived from the (zero) background value.
        let b = bg(3, "XPHB", Some(0), None);
        assert_eq!(
            LanguageRule::from_source_slug(&b.source_slug),
            LanguageRule::Xphb,
            "XPHB wins over language_count 0"
        );
    }

    /// Legacy origin keeps using the background's own numbers.
    #[test]
    fn phb_origin_uses_background_numbers() {
        assert_eq!(LanguageRule::from_source_slug("PHB"), LanguageRule::Legacy);
        // Acolyte PHB: [{"anyStandard": 2}]
        let prof: serde_json::Value = serde_json::json!([{"anyStandard": 2}]);
        let parsed = crate::models::compendium::parse_language_proficiencies(&Some(prof.clone()));
        assert_eq!(parsed.choice_count(), 2);
        // No blob: falls back to the count column.
        let parsed = crate::models::compendium::parse_language_proficiencies(&None);
        assert!(parsed.is_empty());
        assert_eq!(bg(2, "PHB", Some(1), None).language_count, Some(1));
    }

    /// Mixed set: each background resolves independently of the others.
    #[test]
    fn mixed_origins_resolve_per_background() {
        let list = [bg(3, "XPHB", Some(0), None), bg(2, "PHB", Some(2), None)];
        let rules: Vec<LanguageRule> = list
            .iter()
            .map(|b| LanguageRule::from_source_slug(&b.source_slug))
            .collect();
        assert_eq!(rules, vec![LanguageRule::Xphb, LanguageRule::Legacy]);
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use crate::app::App;
    use crate::client::ApiClient;
    use crate::models::compendium::Background;
    use ratatui::{Terminal, backend::TestBackend};

    fn xphb_app() -> App {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        // Real API shape for XPHB backgrounds: language_count 0, no blob.
        app.backgrounds = vec![Background {
            id: 3,
            name: "Acolyte".into(),
            source_id: 3,
            source_slug: "XPHB".into(),
            skill_proficiencies: None,
            tool_proficiencies: None,
            language_count: Some(0),
            language_proficiencies: None,
            starting_equipment: None,
            entries: None,
            grants_bonus_feat: false,
            granted_feat_id: None,
            ability_bonuses: None,
            image_url: None,
            fluff_text: None,
        }];
        app.builder.bg_id = Some(3);
        app
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    fn draw(app: &mut App) -> String {
        let backend = TestBackend::new(120, 30);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| super::render(app, f, f.area())).unwrap();
        buffer_text(&terminal)
    }

    #[test]
    fn title_shows_zero_of_two_then_two_of_two_for_xphb() {
        let mut app = xphb_app();

        // Before choosing anything: (0/2), one consistent statement.
        let text = draw(&mut app);
        assert!(text.contains("(0/2)"), "title must read (0/2): {text}");
        assert!(
            !text.contains("(0/0)"),
            "the dead (0/0) title must be gone: {text}"
        );
        assert!(
            !text.contains("exactly 0"),
            "Info must stop claiming 0 languages: {text}"
        );
        assert!(
            text.contains("exactly 2 language(s)"),
            "Info must agree on 2: {text}"
        );

        // Choose two languages.
        app.builder.list_state.select(Some(0)); // Common Sign Language
        handle_key(&mut app, KeyEvent::from(KeyCode::Char(' ')));
        app.builder.list_state.select(Some(1)); // Draconic
        handle_key(&mut app, KeyEvent::from(KeyCode::Char(' ')));
        let text = draw(&mut app);
        assert!(text.contains("(2/2)"), "title must read (2/2): {text}");
    }

    #[test]
    fn enter_is_rejected_until_two_languages_are_chosen() {
        let mut app = xphb_app();
        app.builder.step = CharacterCreationStep::Languages;
        handle_key(&mut app, KeyEvent::from(KeyCode::Char(' ')));
        // Only one language chosen: Enter must not advance.
        handle_key(&mut app, KeyEvent::from(KeyCode::Enter));
        assert_eq!(
            app.builder.step,
            CharacterCreationStep::Languages,
            "Enter before the requirement is met must stay on Languages"
        );
        assert!(app.status_msg.contains("exactly 2"), "{}", app.status_msg);

        // Second language: Enter now advances.
        app.builder.list_state.select(Some(1));
        handle_key(&mut app, KeyEvent::from(KeyCode::Char(' ')));
        handle_key(&mut app, KeyEvent::from(KeyCode::Enter));
        assert_eq!(app.builder.step, CharacterCreationStep::Abilities);
    }
}
