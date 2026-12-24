use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};

use crate::app::{App, Click};
use adventure_sheet_core::sheet::actions_view::{
    ActionRow, ActionsSubTab, Activation, AttackRow, FeatureRow, SharedPool, SpellRef, Uses,
    ordinal,
};

/// Widths of the attack table: name, range, hit/DC, damage, type. The notes
/// column takes whatever is left.
const COLUMNS: [usize; 5] = [22, 16, 8, 18, 22];
const INDENT: &str = "  ";
/// Features show this many lines of text; the rest is in the detail popup.
const FEATURE_LINES: usize = 2;

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Length(2), // Nav bar
        Constraint::Min(0),    // Content
    ])
    .split(area);

    render_nav_bar(app, frame, chunks[0]);
    app.mouse.page.set(chunks[1]);
    render_rows(app, frame, chunks[1]);
}

fn render_nav_bar(app: &App, frame: &mut Frame, area: Rect) {
    let tabs = [
        (ActionsSubTab::All, " All "),
        (ActionsSubTab::Attack, " Attack "),
        (ActionsSubTab::Action, " Action "),
        (ActionsSubTab::BonusAction, " Bonus Action "),
        (ActionsSubTab::Reaction, " Reaction "),
        (ActionsSubTab::Other, " Other "),
        (ActionsSubTab::LimitedUse, " Limited Use "),
    ];

    let mut line = Vec::new();
    line.push(Span::raw("   ")); // padding

    for (idx, (tab, label)) in tabs.iter().enumerate() {
        let style = if app.actions_sub_tab == *tab {
            Style::default()
                .bg(Color::White)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(Color::Gray)
        };
        line.push(Span::styled(*label, style));
        if idx < tabs.len() - 1 {
            line.push(Span::raw(" | "));
        }
    }

    let p = Paragraph::new(Line::from(line));
    frame.render_widget(p, area);

    let spots = tabs
        .iter()
        .flat_map(|(tab, label)| [(label.len(), Some(Click::ActionsTab(*tab))), (3, None)]);
    app.mouse
        .add_line(area, std::iter::once((3, None)).chain(spots));
}

fn render_rows(app: &mut App, frame: &mut Frame, area: Rect) {
    let rows = app.action_rows(app.actions_sub_tab);
    if rows.is_empty() {
        frame.render_widget(
            Paragraph::new("  No limited-use actions.").style(dim()),
            area,
        );
        return;
    }

    // The cursor counts selectable rows only; the list also has headings.
    let selectable: Vec<usize> = (0..rows.len())
        .filter(|i| rows[*i].is_selectable())
        .collect();
    let cursor = app
        .actions_list_state
        .selected()
        .unwrap_or(0)
        .min(selectable.len().saturating_sub(1));
    let selected_row = selectable.get(cursor).copied();

    let width = area.width as usize;
    let items: Vec<ListItem> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let selected = !app.sidebar_focused && Some(i) == selected_row;
            let mut lines = row_lines(row, selected, width);
            // A blank line after everything but headings and table lines.
            let in_table = matches!(row, ActionRow::AttackHeader | ActionRow::Attack(_))
                && matches!(rows.get(i + 1), Some(ActionRow::Attack(_)));
            if !in_table && !matches!(row, ActionRow::Group(_)) {
                lines.push(Line::from(""));
            }
            ListItem::new(lines)
        })
        .collect();

    // Keep the scroll position between frames. On the first row, scroll all the
    // way up so the headings above it stay visible.
    let offset = if cursor == 0 {
        0
    } else {
        app.actions_list_state.offset().min(rows.len() - 1)
    };
    let mut state = ListState::default()
        .with_offset(offset)
        .with_selected(selected_row);
    let heights: Vec<u16> = items.iter().map(|item| item.height() as u16).collect();
    frame.render_stateful_widget(List::new(items), area, &mut state);

    let mut y = area.y;
    for (i, height) in heights.iter().enumerate().skip(state.offset()) {
        let row = Rect::new(area.x, y, area.width, *height).intersection(area);
        if row.is_empty() {
            break;
        }
        if let Some(cursor) = selectable.iter().position(|row| *row == i) {
            // Without the blank line below it.
            let text = u16::from(*height > 1 && row.height == *height);
            let text = Rect::new(row.x, row.y, row.width, row.height - text);
            app.mouse.add(text, Click::Row(cursor));
            if !app.sidebar_focused && Some(i) == selected_row {
                app.mouse.cursor.set(Some(Rect { height: 1, ..row }));
            }
        }
        y += *height;
    }
    *app.actions_list_state.offset_mut() = state.offset();
    app.actions_list_state.select(Some(cursor));
}

fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

fn title_style(selected: bool) -> Style {
    Style::default()
        .fg(if selected { Color::Yellow } else { Color::Cyan })
        .add_modifier(Modifier::BOLD)
}

fn marker(selected: bool) -> Span<'static> {
    Span::styled(
        if selected { "> " } else { INDENT },
        Style::default().fg(Color::Yellow),
    )
}

fn row_lines(row: &ActionRow, selected: bool, width: usize) -> Vec<Line<'static>> {
    match row {
        ActionRow::Group(title) => vec![Line::from(Span::styled(
            format!("── {title} ──"),
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        ))],
        ActionRow::AttackHeader => vec![table_line(
            INDENT.into(),
            ["ATTACK", "RANGE", "HIT/DC", "DAMAGE", "TYPE"],
            "NOTES",
            [dim(); 6],
        )],
        ActionRow::Attack(attack) => vec![attack_line(attack, selected)],
        ActionRow::Basic(names) => {
            list_lines("Actions in Combat", &names.join(", "), selected, width)
        }
        ActionRow::Spells { title, spells } => {
            let names: Vec<String> = spells.iter().map(spell_label).collect();
            list_lines(title, &names.join(", "), selected, width)
        }
        ActionRow::Feature(feature) => feature_lines(feature, selected, width),
    }
}

fn table_line(
    marker: Span<'static>,
    cells: [&str; 5],
    notes: &str,
    styles: [Style; 6],
) -> Line<'static> {
    let mut spans = vec![marker];
    for ((cell, column), style) in cells.iter().zip(COLUMNS).zip(styles) {
        // One space always separates the columns.
        let text = truncate(cell, column - 1);
        spans.push(Span::styled(format!("{text:<column$}"), style));
    }
    spans.push(Span::styled(notes.to_string(), styles[5]));
    Line::from(spans)
}

fn attack_line(attack: &AttackRow, selected: bool) -> Line<'static> {
    let text = Style::default().fg(Color::White);
    table_line(
        marker(selected),
        [
            &attack.name,
            &attack.range,
            &attack.hit_dc,
            &attack.damage,
            &attack.kind,
        ],
        &attack.notes,
        [
            title_style(selected),
            text,
            Style::default().fg(Color::Yellow),
            text,
            Style::default().fg(Color::Gray),
            dim(),
        ],
    )
}

fn spell_label(spell: &SpellRef) -> String {
    let level = match spell.level {
        0 => "Cantrip".into(),
        n => ordinal(n),
    };
    let mut tags = String::new();
    if spell.concentration {
        tags.push_str(" [C]");
    }
    if spell.ritual {
        tags.push_str(" [R]");
    }
    format!("{}{} ({})", spell.name, tags, level)
}

fn list_lines(title: &str, text: &str, selected: bool, width: usize) -> Vec<Line<'static>> {
    let mut lines = vec![Line::from(vec![
        marker(selected),
        Span::styled(title.to_string(), title_style(selected)),
    ])];
    lines.extend(body_lines(wrap(text, body_width(width))));
    lines
}

fn feature_lines(feature: &FeatureRow, selected: bool, width: usize) -> Vec<Line<'static>> {
    let mut heading = vec![
        marker(selected),
        Span::styled(feature.name.clone(), title_style(selected)),
    ];
    if feature.activation == Activation::Special {
        heading.push(Span::styled(" (Special)", dim()));
    }
    if let Some(uses) = &feature.uses {
        heading.push(Span::raw("  "));
        heading.push(Span::styled(
            format!("{} / {}", counter_label(uses), uses.reset),
            Style::default().fg(Color::Yellow),
        ));
    }

    if let Some(temp_hp) = &feature.temp_hp {
        heading.push(Span::styled(
            format!("  {temp_hp}"),
            Style::default().fg(Color::Green),
        ));
    }

    let mut lines = vec![Line::from(heading)];
    if let Some(pool) = &feature.shares {
        lines.push(Line::from(Span::styled(
            format!("    {}", shared_label(pool)),
            Style::default().fg(Color::Yellow),
        )));
    }
    let summary = feature.description.lines().next().unwrap_or("");
    let mut wrapped = wrap(summary, body_width(width));
    if wrapped.len() > FEATURE_LINES {
        wrapped.truncate(FEATURE_LINES);
        if let Some(last) = wrapped.last_mut() {
            *last = format!("{}…", truncate(last, body_width(width) - 1).trim_end());
        }
    }
    lines.extend(body_lines(wrapped));
    lines
}

/// "[x][ ]" for small pools, "12/15" for big ones, then the die if any.
fn counter_label(uses: &Uses) -> String {
    let mut label = if uses.max <= 8 {
        let spent = (uses.max - uses.current).max(0) as usize;
        "[x]".repeat(spent) + &"[ ]".repeat(uses.current as usize)
    } else {
        format!("{}/{}", uses.current, uses.max)
    };
    if let Some(die) = &uses.die {
        label.push(' ');
        label.push_str(die);
    }
    label
}

/// "Shares Perfect Plan dice [x][ ] d4 • regains 1"
fn shared_label(pool: &SharedPool) -> String {
    let mut label = format!("Shares {} {}", pool.label, counter_label(&pool.uses));
    if pool.regain > 0 {
        label.push_str(&format!(" • regains {}", pool.regain));
    }
    label
}

fn body_width(width: usize) -> usize {
    width.saturating_sub(5).max(20)
}

fn body_lines(lines: Vec<String>) -> impl Iterator<Item = Line<'static>> {
    lines.into_iter().map(|line| {
        Line::from(Span::styled(
            format!("    {line}"),
            Style::default().fg(Color::Gray),
        ))
    })
}

fn truncate(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let kept: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{kept}…")
}

fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_string()),
        }
    }
    lines
}
