use crate::app::App;
use crate::theme;
pub use adventure_sheet_core::builder::languages::*;
use adventure_sheet_core::builder::state::CharacterCreationStep;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Wrap},
};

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
        app.builder_ui.list_state.select(None);
    } else if app.builder_ui.list_state.selected().is_none() {
        app.builder_ui.list_state.select(Some(0));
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

    frame.render_stateful_widget(list, body[0], &mut app.builder_ui.list_state);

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
            app.builder_ui.list_state.select(Some(0));
            app.builder.step = CharacterCreationStep::Species;
            app.status_msg.clear();
        }
        KeyCode::Up => {
            let cur = app.builder_ui.list_state.selected().unwrap_or(0);
            let next = if cur > 0 {
                cur - 1
            } else {
                STANDARD_LANGUAGES.len().saturating_sub(1)
            };
            app.builder_ui.list_state.select(Some(next));
        }
        KeyCode::Down => {
            let cur = app.builder_ui.list_state.selected().unwrap_or(0);
            let next = if cur + 1 < STANDARD_LANGUAGES.len() {
                cur + 1
            } else {
                0
            };
            app.builder_ui.list_state.select(Some(next));
        }
        KeyCode::Char(' ') => {
            app.status_msg.clear();
            if let Some(idx) = app.builder_ui.list_state.selected()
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
                app.builder_ui.list_state.select(Some(0));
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
        app.builder_ui.list_state.select(Some(0)); // Common Sign Language
        handle_key(&mut app, KeyEvent::from(KeyCode::Char(' ')));
        app.builder_ui.list_state.select(Some(1)); // Draconic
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
        app.builder_ui.list_state.select(Some(1));
        handle_key(&mut app, KeyEvent::from(KeyCode::Char(' ')));
        handle_key(&mut app, KeyEvent::from(KeyCode::Enter));
        assert_eq!(app.builder.step, CharacterCreationStep::Abilities);
    }
}
