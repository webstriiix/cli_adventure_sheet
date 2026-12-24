use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Row, Table},
};

use crate::app::{App, Click};
use adventure_sheet_core::sheet::creature_size::pounds;

const CURRENCY_NAMES: [&str; 5] = ["PP", "GP", "EP", "SP", "CP"];
const CURRENCY_COLORS: [Color; 5] = [
    Color::LightBlue,         // PP - platinum
    Color::Yellow,            // GP - gold
    Color::Gray,              // EP - electrum
    Color::White,             // SP - silver
    Color::Rgb(205, 127, 50), // CP - copper
];

fn get_currency_values(ch: &crate::models::character::Character) -> [i32; 5] {
    [ch.pp, ch.gp, ch.ep, ch.sp, ch.cp]
}

fn render_currency_bar(app: &App, frame: &mut Frame, area: Rect) {
    let character = match &app.active_character {
        Some(c) => c,
        None => return,
    };

    let values = get_currency_values(character);
    let mut spans: Vec<Span> = Vec::new();
    let mut spots = vec![(2, None)];
    spans.push(Span::raw("  "));

    for (i, (name, &val)) in CURRENCY_NAMES.iter().zip(values.iter()).enumerate() {
        let is_selected = !app.sidebar_focused && i == app.currency_selected;
        let color = CURRENCY_COLORS[i];

        let style = if is_selected {
            Style::default()
                .fg(Color::Black)
                .bg(color)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(color).add_modifier(Modifier::BOLD)
        };

        let text = format!("{}: {}", name, val);
        spots.extend([(text.len(), Some(Click::Currency(i))), (5, None)]);
        spans.push(Span::styled(text, style));

        if i < 4 {
            spans.push(Span::styled("  |  ", Style::default().fg(Color::DarkGray)));
        }
    }

    let line = Line::from(spans);
    let bar = Paragraph::new(line);
    frame.render_widget(bar, area);
    app.mouse.add_line(area, spots);
}

/// "Carried 63 / 225 lb  Push/drag/lift 450 lb  Size Medium"
fn render_weight_bar(app: &App, frame: &mut Frame, area: Rect) {
    let carried = app.carried_weight();
    let limits = app.carry_limits();
    let label = |text: &'static str| Span::styled(text, Style::default().fg(Color::DarkGray));
    let value = |text: String, color: Color| Span::styled(text, Style::default().fg(color));

    let too_heavy = limits.is_some_and(|l| carried > l.carry);
    let color = if too_heavy { Color::Red } else { Color::White };
    let (carry, lift) = match limits {
        Some(l) => (pounds(l.carry), pounds(l.push_drag_lift)),
        None => ("?".to_string(), "?".to_string()),
    };
    let line = Line::from(vec![
        label("  Carried "),
        value(format!("{} / {carry} lb", pounds(carried)), color),
        label("   Push/Drag/Lift "),
        value(format!("{lift} lb"), Color::White),
        label("   Size "),
        value(app.size_label(), Color::White),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    // Split into currency bar + weight + hint + item table
    let chunks = Layout::vertical([
        Constraint::Length(1), // currency bar
        Constraint::Length(1), // carried weight and capacity
        Constraint::Length(1), // currency help hint
        Constraint::Min(0),    // item table
    ])
    .split(area);

    render_currency_bar(app, frame, chunks[0]);
    render_weight_bar(app, frame, chunks[1]);

    // Currency help hint (only when content panel is focused)
    if !app.sidebar_focused {
        let hint = Line::from(vec![
            Span::raw("  "),
            Span::styled(
                "c",
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" cycle  ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                "[/]",
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" +/-1  ", Style::default().fg(Color::DarkGray)),
            Span::styled(
                "{/}",
                Style::default()
                    .fg(Color::White)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(" +/-10", Style::default().fg(Color::DarkGray)),
        ]);
        frame.render_widget(Paragraph::new(hint), chunks[2]);
        app.mouse.add_hints(frame.buffer_mut(), chunks[2]);
    }

    let table_area = chunks[3];

    if app.char_inventory.is_empty() {
        let msg = if app.sidebar_focused {
            "  Inventory is empty.\n\n  Items will appear here as they are added."
        } else {
            "  Inventory is empty.\n\n  Press 'a' to add an item."
        };
        let text = Paragraph::new(msg).style(Style::default().fg(Color::DarkGray));
        frame.render_widget(text, table_area);
        return;
    }

    let header = Row::new(vec!["Item", "Qty", "Weight", "Equipped", "Attuned"])
        .style(
            Style::default()
                .fg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        )
        .bottom_margin(1);

    let rows: Vec<Row> = app
        .char_inventory
        .iter()
        .map(|item| {
            let name = app.item_name(item.item_id);
            let equipped = if item.is_equipped { "Yes" } else { "No" };
            let weight = app
                .item_weight(item.item_id)
                .map(|w| format!("{} lb", pounds(w * f64::from(item.quantity))))
                .unwrap_or_else(|| "—".to_string());
            let attuned = if item.is_attuned { "Yes" } else { "No" };

            Row::new(vec![
                name,
                format!("{}", item.quantity),
                weight,
                equipped.to_string(),
                attuned.to_string(),
            ])
            .style(Style::default().fg(Color::White))
        })
        .collect();

    let widths = [
        Constraint::Min(20),
        Constraint::Length(6),
        Constraint::Length(9),
        Constraint::Length(10),
        Constraint::Length(10),
    ];

    let mut table = Table::new(rows, widths).header(header);

    if !app.sidebar_focused {
        table = table
            .row_highlight_style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("> ");
    }

    let idx = app.selected_list_index;
    app.sheet_table_state.select(Some(idx));
    frame.render_stateful_widget(table, table_area, &mut app.sheet_table_state);

    // Below the header and its margin.
    let rows = Rect {
        y: table_area.y + 2,
        height: table_area.height.saturating_sub(2),
        ..table_area
    };
    let offset = app.sheet_table_state.offset();
    let count = app.char_inventory.len();
    let selected = (!app.sidebar_focused).then_some(idx);
    app.mouse
        .add_rows(rows, offset, count, selected, Click::Row);
    // The last two columns are switches.
    if rows.width > 46 {
        for (key, x) in [('e', rows.right() - 21), ('t', rows.right() - 10)] {
            let column = Rect {
                x,
                width: 10,
                ..rows
            };
            for (row, i) in column.rows().zip(offset..count) {
                app.mouse.add(row, Click::Switch(i, key));
            }
        }
    }
}
