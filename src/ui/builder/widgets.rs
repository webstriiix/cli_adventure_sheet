//! Shared Ratatui building blocks used by the character creation steps.
//!
//! The creation flow (Class, Background, Species, …) used to hand-roll its own
//! layout math and border styling in every step, which made the steps drift
//! apart visually. These helpers centralise the parts that are genuinely
//! identical so each step only supplies its own content and focus flag.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

/// The active-focus border style shared by every builder panel.
pub fn focus_border(is_focused: bool) -> Style {
    if is_focused {
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::DarkGray)
    }
}

/// The three regions produced by [`split_builder_layout`].
#[derive(Debug, Clone, Copy)]
pub struct BuilderSplitLayout {
    /// Search input strip, three rows tall.
    pub left_search: Rect,
    /// Scrollable picker list filling the rest of the left column.
    pub left_list: Rect,
    /// Right-hand column for details, traits and inline sub-pickers.
    pub right_pane: Rect,
}

/// Split `area` into the standard two-column builder layout.
///
/// `left_pct` is the width of the search + list column (30..=40 is typical);
/// the remainder becomes [`BuilderSplitLayout::right_pane`].
pub fn split_builder_layout(area: Rect, left_pct: u16) -> BuilderSplitLayout {
    let cols = Layout::horizontal([
        Constraint::Percentage(left_pct),
        Constraint::Percentage(100u16.saturating_sub(left_pct)),
    ])
    .split(area);

    let left_rows = Layout::vertical([
        Constraint::Length(3), // Search box
        Constraint::Min(0),    // List
    ])
    .split(cols[0]);

    BuilderSplitLayout {
        left_search: left_rows[0],
        left_list: left_rows[1],
        right_pane: cols[1],
    }
}

/// Render the standard search input with a focus border, block cursor and
/// placeholder text.
pub fn render_builder_search_bar(
    frame: &mut Frame,
    area: Rect,
    query: &str,
    is_focused: bool,
    title: &str,
    placeholder: &str,
) {
    let text = if is_focused {
        format!("{query}█")
    } else if query.is_empty() {
        placeholder.to_string()
    } else {
        query.to_string()
    };

    let p = Paragraph::new(text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(format!(" {title} "))
                .border_style(focus_border(is_focused)),
        )
        .style(if is_focused {
            Style::default().fg(Color::White)
        } else {
            Style::default().fg(Color::DarkGray)
        });

    frame.render_widget(p, area);
}

/// Build the framed block used by the right-hand detail pane.
///
/// `source_badge` renders as a trailing `[XPHB]`-style marker when present.
pub fn render_detail_container<'a>(
    title: &'a str,
    source_badge: Option<&'a str>,
    is_focused: bool,
) -> Block<'a> {
    let mut title_spans = vec![Span::styled(
        format!(" {title} "),
        Style::default().add_modifier(Modifier::BOLD),
    )];
    if let Some(src) = source_badge {
        title_spans.push(Span::styled(
            format!("[{src}] "),
            Style::default().fg(Color::DarkGray),
        ));
    }

    Block::default()
        .borders(Borders::ALL)
        .title(Line::from(title_spans))
        .border_style(focus_border(is_focused))
}

/// Build the framed block used by the left-hand picker list.
pub fn render_list_container<'a>(title: &'a str, is_focused: bool) -> Block<'a> {
    Block::default()
        .borders(Borders::ALL)
        .title(format!(" {title} "))
        .border_style(focus_border(is_focused))
}

/// The highlight style applied to the currently selected list row.
pub fn list_highlight_style() -> Style {
    Style::default()
        .bg(Color::Cyan)
        .fg(Color::Black)
        .add_modifier(Modifier::BOLD)
}
