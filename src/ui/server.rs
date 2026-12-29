use ratatui::{
    Frame,
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

use crate::app::App;

pub fn render(app: &App, frame: &mut Frame) {
    let popup = crate::ui::centered_rect(70, 70, frame.area());
    frame.render_widget(Clear, popup);

    let block = Block::default()
        .title(" Server ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Cyan));
    let inner = block.inner(popup);
    frame.render_widget(block, popup);

    let chunks = Layout::vertical([
        Constraint::Length(5), // what to type
        Constraint::Length(3), // address
        Constraint::Length(2), // keys
        Constraint::Min(1),    // error
    ])
    .split(inner);

    let intro = Paragraph::new(
        "Type the address of the Adventure Sheet server you use, such as \
         https://dnd.example.com. You log in with your account on the next screen. \
         Characters and login are kept separately for each server. \
         A server that was asleep can take a minute to answer.",
    )
    .wrap(Wrap { trim: true });
    frame.render_widget(intro, chunks[0]);

    // Keep the end in view when the address is wider than the box.
    let text = app.server_input.display_with_cursor();
    let width = usize::from(chunks[1].width.saturating_sub(2));
    let hidden = text.chars().count().saturating_sub(width);
    let input = Paragraph::new(text.chars().skip(hidden).collect::<String>()).block(
        Block::default()
            .title("Address")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::Yellow)),
    );
    frame.render_widget(input, chunks[1]);

    let bold = Style::default().add_modifier(Modifier::BOLD);
    let help = Paragraph::new(Line::from(vec![
        Span::styled("Enter", bold),
        Span::raw(" connect  "),
        Span::styled("Ctrl+U", bold),
        Span::raw(" clear  "),
        Span::styled("Esc", bold),
        Span::raw(if app.server_back.is_some() {
            " back"
        } else {
            " quit"
        }),
    ]))
    .style(Style::default().fg(Color::DarkGray));
    let hints = crate::ui::shortcuts::render_hint(app, frame, chunks[2]);
    frame.render_widget(help, hints);

    let error = Paragraph::new(app.server_error.as_str())
        .style(Style::default().fg(Color::Red))
        .wrap(Wrap { trim: true });
    frame.render_widget(error, chunks[3]);
}
