use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};

use crate::app::App;
use crate::app::ui_state::AuthMode;

pub fn render(app: &App, frame: &mut Frame) {
    let area = frame.area();

    // Center a box
    let popup = crate::ui::centered_rect(50, 60, area);
    frame.render_widget(Clear, popup);

    let title = match app.auth_mode {
        AuthMode::Login => " Login ",
        AuthMode::Signup => " Sign Up ",
    };

    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let field_count = if app.auth_mode == AuthMode::Signup {
        3
    } else {
        2
    };

    // Layout: fields + spacing + help + status
    let mut constraints = Vec::new();
    for _ in 0..field_count {
        constraints.push(Constraint::Length(3));
    }
    constraints.push(Constraint::Length(1)); // server
    constraints.push(Constraint::Length(2)); // help text
    constraints.push(Constraint::Min(1)); // status

    let chunks = Layout::vertical(constraints).split(inner);

    let fields: Vec<(&str, usize)> = if app.auth_mode == AuthMode::Signup {
        vec![("Username", 2), ("Email", 0), ("Password", 1)]
    } else {
        vec![("Email", 0), ("Password", 1)]
    };

    for (i, (label, field_idx)) in fields.iter().enumerate() {
        let is_focused = app.auth_focus == i;
        let border_color = if is_focused {
            Color::Yellow
        } else {
            Color::Gray
        };

        let display_text = if *label == "Password" {
            "*".repeat(app.auth_fields[*field_idx].len())
        } else {
            app.auth_fields[*field_idx].clone()
        };

        let cursor_text = if is_focused {
            format!("{display_text}_")
        } else {
            display_text
        };

        let input = Paragraph::new(cursor_text).block(
            Block::default()
                .title(*label)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(border_color)),
        );
        frame.render_widget(input, chunks[i]);
    }

    let url = app.client.base_url();
    let mut server = vec![Span::raw(format!(
        "Server: {}",
        crate::utils::server::display(url)
    ))];
    if crate::utils::server::is_unencrypted(url) {
        server.push(Span::styled(
            " (http: password is not encrypted)",
            Style::default().fg(Color::Yellow),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(server)), chunks[field_count]);

    // Help text
    let help_idx = field_count + 1;
    let help = Paragraph::new(vec![
        Line::from(vec![
            Span::styled("Tab", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" next field  "),
            Span::styled("Enter", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" submit  "),
            Span::styled("F2", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" toggle login/signup"),
        ]),
        Line::from(vec![
            Span::styled("Esc", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" quit  "),
            Span::styled("F3", Style::default().add_modifier(Modifier::BOLD)),
            Span::raw(" change server"),
        ]),
    ])
    .style(Style::default().fg(Color::DarkGray));
    frame.render_widget(help, chunks[help_idx]);
    // On the second line, which has room for it.
    let second = chunks[help_idx].rows().nth(1).unwrap_or_default();
    crate::ui::shortcuts::render_hint(app, frame, second);
    // ... other code ...
    // Status message
    let status_idx = field_count + 2;
    if !app.status_msg.is_empty() {
        let status = Paragraph::new(app.status_msg.as_str()).style(Style::default().fg(Color::Red));
        frame.render_widget(status, chunks[status_idx]);
    }
}
