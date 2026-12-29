use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, Paragraph, Wrap},
};

use crossterm::event::KeyCode;

use crate::app::{App, Click};

pub fn render(app: &mut App, frame: &mut Frame) {
    let area = frame.area();

    let chunks = Layout::vertical([
        Constraint::Length(3), // title
        Constraint::Min(5),    // list
        Constraint::Length(2), // help + status
    ])
    .split(area);

    let title = Paragraph::new(Line::from(vec![
        Span::styled(
            " Your Characters ",
            Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(
                "  {} (S to change server)",
                crate::utils::server::display(app.client.base_url())
            ),
            Style::default().fg(Color::DarkGray),
        ),
        Span::styled(
            app.refresh_label()
                .map(|label| format!("  [{label}]"))
                .unwrap_or_default(),
            Style::default().fg(Color::Yellow),
        ),
    ]))
    .block(Block::default().borders(Borders::BOTTOM));
    frame.render_widget(title, chunks[0]);

    if app.characters.is_empty() {
        let empty = Paragraph::new(
            "  No characters yet. Press N to create one or I to import a JSON file.",
        )
        .style(Style::default().fg(Color::DarkGray))
        .block(
            Block::default()
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Gray)),
        );
        frame.render_widget(empty, chunks[1]);
    } else {
        let items: Vec<ListItem> = app
            .characters
            .iter()
            .map(|ch| {
                // The level comes from the class levels, not from XP: the API
                // levels a character up without touching XP. Unknown → "Lvl ?".
                let level = app.character_levels.get(&ch.id).copied();
                let hp_color = if ch.current_hp <= ch.max_hp / 4 {
                    Color::Red
                } else if ch.current_hp <= ch.max_hp / 2 {
                    Color::Yellow
                } else {
                    Color::Green
                };

                let is_draft = ch.name.starts_with("[DRAFT]");
                let display_name = if is_draft {
                    let name_stripped = ch.name.trim_start_matches("[DRAFT]").trim();
                    if name_stripped.is_empty() {
                        "Untitled".to_string()
                    } else {
                        name_stripped.to_string()
                    }
                } else {
                    ch.name.clone()
                };

                let mut spans = vec![Span::styled(
                    display_name,
                    Style::default().fg(Color::White),
                )];
                if is_draft {
                    spans.push(Span::styled(
                        " [Draft]",
                        Style::default()
                            .fg(Color::LightYellow)
                            .add_modifier(Modifier::BOLD),
                    ));
                }
                spans.push(Span::styled(
                    match level {
                        Some(level) => format!("  Lvl {level}"),
                        None => "  Lvl ?".to_string(),
                    },
                    Style::default().fg(Color::DarkGray),
                ));
                spans.push(Span::styled(
                    format!("  HP {}/{}", ch.current_hp, ch.max_hp),
                    Style::default().fg(hp_color),
                ));

                let line = Line::from(spans);

                ListItem::new(line)
            })
            .collect();

        let list = List::new(items)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Gray)),
            )
            .highlight_style(
                Style::default()
                    .fg(Color::Yellow)
                    .add_modifier(Modifier::BOLD),
            )
            .highlight_symbol("> ");
        let idx = app.selected_char;
        app.char_list_state.select(Some(idx));
        frame.render_stateful_widget(list, chunks[1], &mut app.char_list_state);
        let rows = chunks[1].inner(Margin::new(1, 1));
        let (offset, count) = (app.char_list_state.offset(), app.characters.len());
        app.mouse
            .add_rows(rows, offset, count, Some(idx), Click::Character);
    }

    let mut help_lines = vec![Line::from(vec![
        Span::styled("↑↓", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" navigate  "),
        Span::styled("Enter", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" view/resume  "),
        Span::styled("e", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" edit  "),
        Span::styled("E", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" raw edit  "),
        Span::styled("D", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" delete  "),
        Span::styled("N", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" new  "),
        Span::styled("I", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" import  "),
        Span::styled("R", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" refresh  "),
        Span::styled("L", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" logout  "),
        Span::styled("Esc", Style::default().add_modifier(Modifier::BOLD)),
        Span::raw(" quit"),
    ])];

    if !app.status_msg.is_empty() {
        help_lines.push(Line::from(Span::styled(
            app.status_msg.as_str(),
            Style::default().fg(Color::DarkGray),
        )));
    }

    let help = Paragraph::new(help_lines).style(Style::default().fg(Color::DarkGray));
    let hints = crate::ui::shortcuts::render_hint(app, frame, chunks[2]);
    frame.render_widget(help, hints);
    app.mouse.add_hints(frame.buffer_mut(), hints);

    // Delete confirmation popup
    if app.delete_confirm {
        let char_name = app
            .characters
            .get(app.selected_char)
            .map(|c| c.name.as_str())
            .unwrap_or("this character");

        let popup_area = centered_popup(area, 50, 5);
        app.mouse
            .open_popup(frame.buffer_mut(), popup_area, Click::Key(KeyCode::Esc));
        let msg = format!(
            " Delete \"{}\"? (Y to confirm, any other key cancels) ",
            char_name
        );
        let popup = Paragraph::new(msg)
            .style(Style::default().fg(Color::White))
            .block(
                Block::default()
                    .title(" Confirm Delete ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)),
            );
        frame.render_widget(Clear, popup_area);
        frame.render_widget(popup, popup_area);
    }

    // Resume-or-discard local draft prompt
    if let Some(prompt) = &app.draft_resume_prompt {
        use crate::app::ui_state::DraftResumePrompt;
        let (title, msg) = match prompt {
            DraftResumePrompt::Found => (
                " Resume Draft? ",
                " An unfinished character draft was found.\n  [R] Resume    [D] Discard    [Esc] Cancel "
                    .to_string(),
            ),
            DraftResumePrompt::Unusable(reason) => (
                " Draft Unusable ",
                format!(" {reason}\n  [D] Discard and start fresh    [Esc] Cancel "),
            ),
        };
        let popup_area = centered_popup(area, 70, 6);
        app.mouse
            .open_popup(frame.buffer_mut(), popup_area, Click::Key(KeyCode::Esc));
        let popup = Paragraph::new(msg)
            .style(Style::default().fg(Color::White))
            .wrap(Wrap { trim: false })
            .block(
                Block::default()
                    .title(title)
                    .borders(Borders::ALL)
                    .border_style(
                        Style::default()
                            .fg(Color::Yellow)
                            .add_modifier(Modifier::BOLD),
                    ),
            );
        frame.render_widget(Clear, popup_area);
        frame.render_widget(popup, popup_area);
        app.mouse.add_brackets(frame.buffer_mut(), popup_area);
    }

    if let Some(prompt) = &app.import_prompt {
        render_import_prompt(app, prompt, frame, area);
    }
}

/// Popup for importing a character from a JSON file.
fn render_import_prompt(
    app: &App,
    prompt: &crate::app::ui_state::ImportPrompt,
    frame: &mut Frame,
    area: ratatui::layout::Rect,
) {
    use crate::app::ui_state::ImportPrompt;

    let bold = Style::default().add_modifier(Modifier::BOLD);
    let (title, lines) = match prompt {
        ImportPrompt::Path { input, errors } => {
            let mut lines = vec![
                Line::from("Path to the character JSON file:"),
                Line::from(Span::styled(
                    input.display_with_cursor(),
                    Style::default().fg(Color::Yellow),
                )),
                Line::from(""),
            ];
            lines.extend(errors.iter().map(|e| {
                Line::from(Span::styled(
                    format!("✗ {e}"),
                    Style::default().fg(Color::Red),
                ))
            }));
            lines.push(Line::from(Span::styled(
                "[Enter] Check file    [Esc] Cancel",
                bold,
            )));
            (" Import Character ", lines)
        }
        ImportPrompt::Review(prepared) => {
            let mut lines: Vec<Line> = prepared
                .summary
                .iter()
                .map(|s| Line::from(s.as_str()))
                .collect();
            lines.push(Line::from(""));
            lines.extend(prepared.warnings.iter().map(|w| {
                Line::from(Span::styled(
                    format!("! {w}"),
                    Style::default().fg(Color::Yellow),
                ))
            }));
            lines.push(Line::from(Span::styled(
                "[Enter] Import    [Esc] Back",
                bold,
            )));
            (" Import This Character? ", lines)
        }
    };

    let width = (area.width * 80 / 100).max(20).min(area.width);
    let inner_width = usize::from(width.saturating_sub(2)).max(1);
    // Word wrapping can need one more row than the plain character count.
    let rows: usize = lines
        .iter()
        .map(|l| match l.width().div_ceil(inner_width) {
            0 | 1 => 1,
            n => n + 1,
        })
        .sum();
    let height = u16::try_from(rows + 2).unwrap_or(u16::MAX).min(area.height);
    let popup_area = centered_popup(area, 80, height);
    // A click beside it keeps the typed path.
    app.mouse
        .open_popup(frame.buffer_mut(), popup_area, Click::Nothing);
    let popup = Paragraph::new(lines).wrap(Wrap { trim: false }).block(
        Block::default()
            .title(title)
            .borders(Borders::ALL)
            .border_style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
    );
    frame.render_widget(Clear, popup_area);
    frame.render_widget(popup, popup_area);
    app.mouse.add_brackets(frame.buffer_mut(), popup_area);
}

fn centered_popup(
    area: ratatui::layout::Rect,
    width_pct: u16,
    height: u16,
) -> ratatui::layout::Rect {
    let popup_w = area.width * width_pct / 100;
    let popup_x = area.x + (area.width.saturating_sub(popup_w)) / 2;
    let popup_y = area.y + (area.height.saturating_sub(height)) / 2;
    ratatui::layout::Rect::new(popup_x, popup_y, popup_w, height)
}
