//! Scrollable page of titled sections, shared by the Prof. & Training and
//! Background tabs.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::app::App;

const INDENT: usize = 2;
/// Column the values start in, wide enough for "Saving Throws".
const LABEL_WIDTH: usize = 16;

/// Lines of an info tab, wrapped to a fixed width as they are added.
///
/// The page wraps text itself so it knows its own height: scrolling can then
/// stop at the last line, and long values stay aligned with their column.
pub struct InfoPage {
    width: usize,
    lines: Vec<Line<'static>>,
}

impl InfoPage {
    pub fn new(area: Rect) -> Self {
        Self {
            width: area.width as usize,
            lines: Vec::new(),
        }
    }

    /// Start a section, with a blank line before every one but the first.
    pub fn section(&mut self, title: &str) {
        if !self.lines.is_empty() {
            self.lines.push(Line::default());
        }
        self.lines.push(Line::styled(
            format!("{:INDENT$}{}", "", title.to_uppercase()),
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ));
    }

    /// A label with its value in the column next to it.
    pub fn row(&mut self, label: &str, value: &str) {
        let label_style = Style::default().fg(Color::DarkGray);
        let value_style = Style::default().fg(Color::White);
        let column = INDENT + LABEL_WIDTH;
        // A label too long for its column gets a line of its own.
        let mut lead = if Span::raw(label).width() < LABEL_WIDTH {
            format!("{:INDENT$}{label:LABEL_WIDTH$}", "")
        } else {
            self.lines
                .push(Line::styled(format!("{:INDENT$}{label}", ""), label_style));
            " ".repeat(column)
        };
        for part in wrap(value, self.width.saturating_sub(column + 1)) {
            self.lines.push(Line::from(vec![
                Span::styled(lead, label_style),
                Span::styled(part, value_style),
            ]));
            lead = " ".repeat(column);
        }
    }

    pub fn text(&mut self, text: &str) {
        self.paragraph(text, Color::White);
    }

    /// Dimmed text for empty states and hints.
    pub fn note(&mut self, text: &str) {
        self.paragraph(text, Color::DarkGray);
    }

    fn paragraph(&mut self, text: &str, color: Color) {
        for part in wrap(text, self.width.saturating_sub(INDENT + 1)) {
            self.lines.push(Line::styled(
                format!("{:INDENT$}{part}", ""),
                Style::default().fg(color),
            ));
        }
    }

    /// Draw the page at the current scroll position. The last row turns into
    /// a hint while there is more text below.
    pub fn render(self, app: &App, frame: &mut Frame, area: Rect) {
        let height = area.height as usize;
        let hidden = self.lines.len().saturating_sub(height);
        app.content_scroll_max.set(hidden);
        let scroll = app.content_scroll.min(hidden);

        frame.render_widget(Paragraph::new(self.lines).scroll((scroll as u16, 0)), area);

        if scroll < hidden && height > 1 {
            let row = Rect {
                y: area.y + area.height - 1,
                height: 1,
                ..area
            };
            let hint = format!("{:INDENT$}↓ more", "");
            let fill = " ".repeat(self.width.saturating_sub(Span::raw(&hint).width()));
            frame.render_widget(
                Paragraph::new(hint + &fill).style(Style::default().fg(Color::Yellow)),
                row,
            );
        }
    }
}

/// Break `text` into lines of at most `width` columns, between words. A
/// non-breaking space keeps two words together and is drawn as a space.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split([' ', '\n']).filter(|w| !w.is_empty()) {
        let joined = Span::raw(&line).width() + 1 + Span::raw(word).width();
        if !line.is_empty() && joined > width {
            lines.push(std::mem::take(&mut line));
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
        .into_iter()
        .map(|line| line.replace('\u{a0}', " "))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::wrap;

    #[test]
    fn wraps_between_words_only() {
        assert_eq!(wrap("one two three", 8), ["one two", "three"]);
        assert_eq!(wrap("one two\u{a0}three", 8), ["one", "two three"]);
        assert_eq!(wrap("  spaced   out ", 20), ["spaced out"]);
    }
}
