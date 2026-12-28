//! The menu that asks what to save the character as.

use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::app::ui_state::ExportKind;
use crate::app::{App, Click};

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let Some(selected) = app.export_menu else {
        return;
    };
    let inner = super::dice::popup(app, frame, area, (46, 6), "Export");
    let line =
        |i: usize| Rect::new(inner.x, inner.y + i as u16, inner.width, 1).intersection(inner);
    for (i, kind) in ExportKind::ALL.into_iter().enumerate() {
        let style = if i == selected {
            Style::new()
                .fg(Color::Black)
                .bg(Color::Cyan)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(Color::White)
        };
        let text = format!("  {}  {}", kind.key(), kind.label());
        frame.render_widget(Paragraph::new(text).style(style), line(i));
        app.mouse
            .add(line(i), Click::Key(KeyCode::Char(kind.key())));
    }
    let keys = line(ExportKind::ALL.len() + 1);
    let bold = Style::new().add_modifier(Modifier::BOLD);
    let hints = Line::from(vec![
        Span::raw("  "),
        Span::styled("Enter", bold),
        Span::raw(" save  "),
        Span::styled("Esc", bold),
        Span::raw(" close"),
    ]);
    frame.render_widget(Paragraph::new(hints), keys);
    app.mouse.add_hints(frame.buffer_mut(), keys);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::client::ApiClient;
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn shows_a_line_per_kind() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        app.export_menu = Some(0);
        let mut terminal = Terminal::new(TestBackend::new(60, 12)).unwrap();
        terminal.draw(|f| render(&app, f, f.area())).unwrap();
        let screen = terminal.backend().to_string();
        for text in [
            "p  PDF character sheet, to print",
            "j  JSON for",
            "Enter save",
        ] {
            assert!(screen.contains(text), "{text}\n{screen}");
        }
    }
}
