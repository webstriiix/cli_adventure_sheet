//! The popup for damage, healing and temporary hit points.

use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::Paragraph,
};

use crate::app::ui_state::HpKind;
use crate::app::{App, Click};

const STEPS: [i32; 3] = [1, 5, 10];

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let (Some(prompt), Some(character)) = (app.hp_prompt, &app.active_character) else {
        return;
    };
    let bold = |color| Style::new().fg(color).add_modifier(Modifier::BOLD);
    let dim = Style::new().fg(Color::DarkGray);
    let inner = super::dice::popup(app, frame, area, (46, 7), "HP");
    let [kinds, _, amount, _, keys] = std::array::from_fn(|i| {
        let y = inner.y + i as u16;
        Rect::new(inner.x, y, inner.width, 1).intersection(inner)
    });

    let mut tabs = vec![Span::raw("  ")];
    let mut spots = vec![(2, None)];
    for kind in HpKind::ALL {
        let (label, color) = match kind {
            HpKind::Damage => (" - Damage ", Color::Red),
            HpKind::Heal => (" + Heal ", Color::Green),
            HpKind::Temporary => (" t Temporary ", Color::Blue),
        };
        let style = if kind == prompt.kind {
            Style::new()
                .fg(Color::Black)
                .bg(color)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::new().fg(color)
        };
        tabs.extend([Span::styled(label, style), Span::raw(" ")]);
        spots.extend([(label.len(), Some(Click::HpKind(kind))), (1, None)]);
    }
    frame.render_widget(Paragraph::new(Line::from(tabs)), kinds);
    app.mouse.add_line(kinds, spots);

    // What is typed, what comes out, and buttons for the mouse.
    let (hp, temporary) =
        prompt
            .change()
            .apply(character.current_hp, character.max_hp, character.temp_hp);
    let result = |hp: i32, temporary: i32| match temporary {
        0 => hp.to_string(),
        extra => format!("{hp}+{extra}"),
    };
    let typed = format!("  {}▌", prompt.amount);
    let change = format!(
        "  {} → {}",
        result(character.current_hp, character.temp_hp),
        result(hp, temporary)
    );
    let mut line = vec![
        Span::styled(format!("{typed:<8}"), bold(Color::Yellow)),
        Span::styled(format!("{change:<18}"), Style::new().fg(Color::White)),
    ];
    let mut spots = vec![(26, None)];
    for step in STEPS {
        let label = format!(" +{step} ");
        spots.extend([(label.len(), Some(Click::HpAmount(step))), (1, None)]);
        line.extend([
            Span::styled(label, Style::new().fg(Color::Gray)),
            " ".into(),
        ]);
    }
    frame.render_widget(Paragraph::new(Line::from(line)), amount);
    app.mouse.add_line(amount, spots);

    let mut line = vec![Span::raw("  ")];
    for (key, what) in [
        ("Enter", " save  "),
        ("Tab", " switch  "),
        ("Esc", " close"),
    ] {
        line.extend([
            Span::styled(key, bold(Color::White)),
            Span::styled(what, dim),
        ]);
    }
    frame.render_widget(Paragraph::new(Line::from(line)), keys);
    app.mouse.add_hints(frame.buffer_mut(), keys);
}
