//! The dice popup and the searchable list of rolls.

use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph},
};

use crossterm::event::KeyCode;

use crate::app::dice::{D20Mode, DiceTray, RollKind};
use crate::app::{App, Click};
use crate::ui::dice_screen::panel;

/// Dice listed one by one in the result; more than this only shows the sum.
const MAX_LISTED: usize = 12;
/// Lines below the tray: result, formula, effect or note, and two for the keys.
const RESULT_LINES: u16 = 5;

/// A frame in the middle of the screen. Returns what is inside.
pub(crate) fn popup(
    app: &App,
    frame: &mut Frame,
    area: Rect,
    (width, height): (u16, u16),
    title: &str,
) -> Rect {
    let width = width.min(area.width.saturating_sub(2));
    let height = height.min(area.height);
    let area = Rect::new(
        area.x + (area.width - width) / 2,
        area.y + (area.height - height) / 2,
        width,
        height,
    );
    app.mouse
        .open_popup(frame.buffer_mut(), area, Click::Key(KeyCode::Esc));
    framed(frame, area, title)
}

fn framed(frame: &mut Frame, area: Rect, title: &str) -> Rect {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {title} "))
        .title_style(bold(Color::Yellow))
        .border_style(Style::default().fg(Color::Yellow));
    let inner = block.inner(area);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    inner
}

fn bold(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

fn dim() -> Style {
    Style::default().fg(Color::DarkGray)
}

fn key(name: &str, what: &str) -> [Span<'static>; 2] {
    [
        Span::styled(name.to_string(), bold(Color::White)),
        Span::styled(format!(" {what}  "), dim()),
    ]
}

pub fn render_tray(app: &mut App, frame: &mut Frame, area: Rect) {
    let Some(title) = app.dice.as_ref().map(|dice| dice.request.title.clone()) else {
        return;
    };
    let over_app = app.dice.as_ref().is_some_and(|dice| dice.throw.is_some());
    let inner = if over_app {
        let panel = panel(area);
        app.mouse
            .open_popup(frame.buffer_mut(), panel, Click::Nothing);
        framed(frame, panel, &title)
    } else {
        let inner = popup(app, frame, area, (86, 30), &title);
        // A picture of the dice cannot unfold with the rest.
        app.mouse.popup.set(None);
        inner
    };
    // Enter skips the animation, and closes the result.
    app.mouse.add(area, Click::Key(KeyCode::Enter));

    let Some(dice) = &mut app.dice else { return };
    if let Some(throw) = &dice.throw {
        app.dice_screen.render_over(dice, throw, area);
        frame.render_widget(
            Paragraph::new(result_lines(dice, inner.width)).centered(),
            inner,
        );
        let keys = Rect::new(inner.x, inner.y + 3, inner.width, 2).intersection(inner);
        app.mouse.add_hints(frame.buffer_mut(), keys);
        return;
    }
    let [arena, result] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(RESULT_LINES)]).areas(inner);

    // tinhorn places its sparks in cells, so it has to know the size.
    dice.tray.arena_w = arena.width.into();
    dice.tray.arena_h = arena.height.into();
    app.dice_screen.render(dice, arena, frame.buffer_mut());
    frame.render_widget(
        Paragraph::new(result_lines(dice, result.width)).centered(),
        result,
    );
    let keys = Rect::new(result.x, result.y + 3, result.width, 2).intersection(result);
    app.mouse.add_hints(frame.buffer_mut(), keys);
}

fn result_lines(dice: &DiceTray, width: u16) -> Vec<Line<'static>> {
    if !dice.finished {
        let mut keys = Vec::from(key("Enter", "skip"));
        keys.extend(key("Esc", "close"));
        return vec![
            Line::from(Span::styled("Rolling...", bold(Color::Yellow))),
            Line::from(dice.request.label()),
            Line::from(Span::styled(dice.request.shown_note(), dim())),
            Line::from(keys),
        ];
    }

    let mut result = sum(dice);
    match dice.natural() {
        Some(20) => result.push(Span::styled("  NATURAL 20!", bold(Color::Green))),
        Some(1) => result.push(Span::styled("  NATURAL 1", bold(Color::Red))),
        _ => {}
    }

    let last = if dice.effect.is_empty() {
        Span::styled(dice.request.shown_note(), dim())
    } else {
        Span::styled(dice.effect.clone(), Style::default().fg(Color::Yellow))
    };

    let mut keys = Vec::new();
    if dice.request.damage.is_some() {
        if dice.is_critical() {
            keys.extend(key("d", "critical damage"));
        } else {
            keys.extend(key("d", "damage"));
            keys.extend(key("c", "critical"));
        }
        if dice.request.two_handed.is_some() {
            if dice.request.both_hands {
                keys.extend(key("v", "one hand"));
            } else {
                keys.extend(key("v", "two hands"));
            }
        }
    }
    keys.extend(key("r", "again"));
    let mut modes = Vec::new();
    if matches!(dice.request.kind, RollKind::D20(_)) {
        modes.extend(key("a", "advantage"));
        modes.extend(key("s", "disadvantage"));
        modes.extend(key("n", "normal"));
    }
    let close = key("Esc", "close");

    let mut lines = vec![
        Line::from(result),
        Line::from(Span::styled(dice.request.label(), dim())),
        Line::from(last),
    ];
    let one_line = Line::from([&keys[..], &modes, &close].concat());
    if one_line.width() <= width.into() {
        lines.push(one_line);
    } else {
        keys.extend(close);
        lines.extend([Line::from(keys), Line::from(modes)]);
    }
    lines
}

/// The whole sum, "17 + 3 = 20". The die that Advantage leaves out is dimmed in
/// brackets.
fn sum(dice: &DiceTray) -> Vec<Span<'static>> {
    let modifier = dice.tray.modifier;
    let mut spans = Vec::new();
    if dice.tray.dice.len() > MAX_LISTED {
        let rolled = dice.total() - modifier;
        spans.push(Span::raw(rolled.to_string()));
    } else {
        let (kept, dropped): (Vec<_>, Vec<_>) = dice.tray.dice.iter().partition(|d| d.kept);
        let values: Vec<String> = kept
            .iter()
            .map(|d| match d.mult {
                1 => d.final_value.to_string(),
                times => format!("{}×{times}", d.final_value),
            })
            .collect();
        spans.push(Span::raw(values.join(" + ")));
        for die in dropped {
            spans.push(Span::styled(format!(" ({})", die.final_value), dim()));
        }
    }
    match modifier {
        0 => {}
        1.. => spans.push(Span::raw(format!(" + {modifier}"))),
        _ => spans.push(Span::raw(format!(" - {}", -modifier))),
    }
    // A single die without a modifier is its own total.
    if dice.tray.dice.len() == 1 && modifier == 0 {
        spans.clear();
    } else {
        spans.push(Span::raw(" = "));
    }
    spans.push(Span::styled(dice.total().to_string(), bold(Color::Yellow)));
    if let RollKind::Damage(damage) = &dice.request.kind {
        spans.push(Span::raw(format!(" {}", damage.kind)));
    }
    spans
}

/// The slot levels a spell can be cast with, one line each.
pub fn render_slots(app: &App, frame: &mut Frame, area: Rect) {
    let Some(menu) = &app.slot_menu else { return };
    // One line for each level and one for the keys. A list too long for the
    // screen scrolls, with the keys and the arrows.
    let height = menu.options.len() as u16 + 3;
    let inner = popup(app, frame, area, (54, height), &menu.title);
    let [list, keys] = Layout::vertical([Constraint::Min(1), Constraint::Length(1)]).areas(inner);

    let items: Vec<ListItem> = menu
        .options
        .iter()
        .map(|(choice, request)| {
            let damage = match &request.kind {
                RollKind::Damage(damage) => Some(damage),
                _ => request.damage.as_ref(),
            };
            let damage = damage
                .map(|d| format!("{} {}", d.expr(false), d.kind))
                .unwrap_or_default();
            let kind = if choice.pact { "pact slots" } else { "slots" };
            let text = format!(
                "Level {:<3} {:<16} {}/{} {kind}",
                choice.level,
                damage.trim_end(),
                choice.left,
                choice.max
            );
            ListItem::new(text).style(Style::default().fg(Color::White))
        })
        .collect();

    let mut state = ListState::default().with_selected(Some(menu.selected));
    let list_widget = List::new(items)
        .highlight_style(bold(Color::Yellow))
        .highlight_symbol(" > ");
    frame.render_stateful_widget(list_widget, list, &mut state);
    // A click rolls at that level, as the digit does.
    app.mouse.add_rows(
        list,
        state.offset(),
        menu.options.len(),
        Some(menu.selected),
        |i| {
            let level = menu.options[i].0.level.clamp(0, 9) as u8;
            Click::Key(KeyCode::Char(char::from(b'0' + level)))
        },
    );

    let mut line = vec![Span::raw("  ")];
    line.extend(key("Up/Down", "select"));
    line.extend(key("Enter", "roll"));
    line.extend(key("Esc", "close"));
    frame.render_widget(Paragraph::new(Line::from(line)), keys);
    app.mouse.add_hints(frame.buffer_mut(), keys);
}

pub fn render_menu(app: &App, frame: &mut Frame, area: Rect) {
    let Some(menu) = &app.roll_menu else { return };
    let mode = match menu.mode {
        None => "auto, follows conditions",
        Some(D20Mode::Advantage) => "advantage",
        Some(D20Mode::Disadvantage) => "disadvantage",
        Some(D20Mode::Normal) => "normal",
    };
    let title = format!("Roll, d20 {mode}");
    let inner = popup(app, frame, area, (54, 26), &title);
    let [search, hint, list, log, keys] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(u16::from(!app.roll_log.is_empty())),
        Constraint::Length(1),
    ])
    .areas(inner);

    frame.render_widget(
        Paragraph::new(format!("  {}▌", menu.query)).style(Style::default().fg(Color::Yellow)),
        search,
    );
    frame.render_widget(
        Paragraph::new("  Search, or type dice such as 2d6+3").style(dim()),
        hint,
    );

    let width = usize::from(list.width.saturating_sub(24));
    let items: Vec<ListItem> = app
        .menu_choices()
        .iter()
        .map(|choice| {
            let title = format!("{:<width$} ", choice.title);
            ListItem::new(Line::from(vec![
                Span::styled(title, Style::default().fg(Color::White)),
                Span::styled(choice.short_label(), dim()),
            ]))
        })
        .collect();
    let count = items.len();
    if items.is_empty() {
        frame.render_widget(Paragraph::new("   Nothing to roll").style(dim()), list);
    } else {
        let mut state = ListState::default().with_selected(Some(menu.selected));
        let items = List::new(items)
            .highlight_style(bold(Color::Yellow))
            .highlight_symbol(" > ");
        frame.render_stateful_widget(items, list, &mut state);
        app.mouse.add_rows(
            list,
            state.offset(),
            count,
            Some(menu.selected),
            Click::MenuRow,
        );
    }

    let results: Vec<String> = app
        .roll_log
        .iter()
        .map(|(title, total)| format!("{title} {total}"))
        .collect();
    frame.render_widget(
        Paragraph::new(format!("  Last: {}", results.join(", "))).style(dim()),
        log,
    );
    let mut line = vec![Span::raw("  ")];
    line.extend(key("Up/Down", "select"));
    line.extend(key("Tab", "mode"));
    line.extend(key("Enter", "roll"));
    line.extend(key("Esc", "close"));
    frame.render_widget(Paragraph::new(Line::from(line)), keys);
    app.mouse.add_hints(frame.buffer_mut(), keys);
}
