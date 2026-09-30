use crate::app::App;
use crate::models::app_state::CharacterCreationStep;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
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

    // Check selection count
    let selected_count = app.builder.chosen_languages.len();
    let header = format!(
        " Choose 2 Additional Languages (Common is automatic) ({}/2) ",
        selected_count
    );

    // Build language list items with checkboxes
    let items: Vec<ListItem> = STANDARD_LANGUAGES
        .iter()
        .map(|lang| {
            let is_selected = app.builder.chosen_languages.iter().any(|l| l == *lang);
            let prefix = if is_selected { "[X]" } else { "[ ]" };

            let style = if is_selected {
                Style::default()
                    .fg(Color::Green)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::White)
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
                .border_style(
                    Style::default()
                        .fg(Color::Cyan)
                        .add_modifier(Modifier::BOLD),
                ),
        )
        .highlight_style(
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol(">> ");

    frame.render_stateful_widget(list, body[0], &mut app.builder.list_state);

    // Right panel: Info
    let mut info_lines = Vec::new();
    info_lines.push(Line::from(""));
    info_lines.push(Line::from(Span::styled(
        "Languages",
        Style::default()
            .add_modifier(Modifier::BOLD)
            .fg(Color::Yellow),
    )));
    info_lines.push(Line::from(""));
    info_lines.push(Line::from(
        "You gain proficiency in languages based on your race and background.\nYou must select exactly 2 languages from the list.",
    ));
    info_lines.push(Line::from(""));
    info_lines.push(Line::from(
        "Common is always available and does not need to be selected.",
    ));
    info_lines.push(Line::from(""));

    // Show status message if not exactly 2 languages selected
    if selected_count < 2 {
        info_lines.push(Line::from(Span::styled(
            "You must select exactly 2 languages.",
            Style::default().fg(Color::Red),
        )));
    }

    if !app.status_msg.is_empty() {
        info_lines.push(Line::from(Span::styled(
            app.status_msg.clone(),
            Style::default().fg(Color::LightYellow),
        )));
    }

    let info_p = Paragraph::new(info_lines)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Info ")
                .border_style(Style::default().fg(Color::DarkGray)),
        )
        .wrap(Wrap { trim: true });

    frame.render_widget(info_p, body[1]);

    // Footer
    let help = "Space toggle selection   Enter confirm   Esc back to Species";
    let help_p = Paragraph::new(help).style(Style::default().fg(Color::DarkGray));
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
            if let Some(idx) = app.builder.list_state.selected() {
                if let Some(lang) = STANDARD_LANGUAGES.get(idx) {
                    let lang_str = lang.to_string();
                    if app.builder.chosen_languages.iter().any(|l| l == &lang_str) {
                        app.builder.chosen_languages.retain(|l| l != &lang_str);
                    } else if app.builder.chosen_languages.len() < 2 {
                        app.builder.chosen_languages.push(lang_str);
                    } else {
                        app.status_msg = "You have already selected 2 languages.".to_string();
                    }
                }
            }
        }
        KeyCode::Enter => {
            if app.builder.chosen_languages.len() == 2 {
                app.status_msg.clear();
                app.builder.step = CharacterCreationStep::Abilities;
                app.builder.list_state.select(Some(0));
            } else {
                app.status_msg = "You must select exactly 2 languages.".to_string();
            }
        }
        _ => {}
    }
}
