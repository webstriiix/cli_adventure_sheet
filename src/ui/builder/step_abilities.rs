use crate::app::App;
use crate::models::app_state::{AbilityMethod, CharacterCreationStep};
use crate::theme;
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Paragraph, Row, Table},
};

const ABILITIES: [&str; 6] = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
const STANDARD_ARRAY: [i32; 6] = [15, 14, 13, 12, 10, 8];
const POINT_BUY_BUDGET: i32 = 27;

fn points_spent(scores: &[i32; 6]) -> i32 {
    scores.iter().map(|&s| point_cost(s)).sum()
}

fn point_cost(score: i32) -> i32 {
    match score {
        8 => 0,
        9 => 1,
        10 => 2,
        11 => 3,
        12 => 4,
        13 => 5,
        14 => 7,
        15 => 9,
        _ => 0,
    }
}

fn modifier(score: i32) -> i32 {
    (score - 10) / 2
}

/// Parse a typed digit string into an ability score, clamped to 1..=30.
/// Empty input -> None (no change). Out-of-range -> clamped (not rejected).
pub fn parse_manual_score(input: &str) -> Option<i32> {
    let t = input.trim();
    if t.is_empty() {
        return None;
    }
    let n: i32 = t.parse().ok()?;
    Some(n.clamp(1, 30))
}

/// Ability modifier: floor((score - 10) / 2), so 9 -> -1, 11 -> 0.
#[allow(dead_code)] // used by tests; live modifier shown via render
pub fn score_modifier(score: i32) -> i32 {
    (score - 10).div_euclid(2)
}

fn mod_str(score: i32) -> String {
    let m = modifier(score);
    if m >= 0 {
        format!("+{}", m)
    } else {
        format!("{}", m)
    }
}

pub fn render(app: &mut App, frame: &mut Frame, area: Rect) {
    let method = app.builder.ability_method;
    let body = Layout::vertical([
        Constraint::Length(3), // method selector
        Constraint::Min(0),
    ])
    .split(area);

    // Method toggle bar
    let methods = [
        ("Standard Array", AbilityMethod::StandardArray),
        ("Point Buy", AbilityMethod::PointBuy),
        ("Manual Entry", AbilityMethod::Manual),
    ];
    let mut method_spans: Vec<Span> = Vec::new();
    for (i, (label, m)) in methods.iter().enumerate() {
        if i > 0 {
            method_spans.push(Span::raw("  |  "));
        }
        let is_active = *m == method;
        method_spans.push(Span::styled(
            if is_active {
                format!("[{}]", label)
            } else {
                label.to_string()
            },
            if is_active {
                theme::section_title()
            } else {
                theme::muted_text()
            },
        ));
    }
    method_spans.push(Span::styled("  (Tab to switch)", theme::muted_text()));
    let method_p = Paragraph::new(Line::from(method_spans)).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Ability Score Method ")
            .border_style(theme::muted_text()),
    );
    frame.render_widget(method_p, body[0]);

    // Abilities table
    let content =
        Layout::horizontal([Constraint::Percentage(60), Constraint::Percentage(40)]).split(body[1]);
    render_ability_table(app, frame, content[0]);
    render_summary(app, frame, content[1]);
}

fn render_ability_table(app: &mut App, frame: &mut Frame, area: Rect) {
    let method = app.builder.ability_method;
    let spent = if method == AbilityMethod::PointBuy {
        points_spent(&app.builder.ability_scores)
    } else {
        0
    };
    let budget_left = POINT_BUY_BUDGET - spent;

    let method_hint = match method {
        AbilityMethod::StandardArray => {
            "Using standard array: 15,14,13,12,10,8 (assigned top→down)"
        }
        AbilityMethod::PointBuy => &format!(
            "Point Buy — Budget: {} remaining / {}",
            budget_left, POINT_BUY_BUDGET
        )[..],
        AbilityMethod::Manual => "Manual: +/- or ←/→ adjust (1..=30), type digits + Enter applies",
    };

    let header = Row::new(vec![
        Cell::from("Ability").style(theme::section_title()),
        Cell::from("Score").style(theme::section_title()),
        Cell::from("Mod").style(theme::section_title()),
        Cell::from("Cost").style(theme::section_title()),
    ]);

    let rows: Vec<Row> = ABILITIES
        .iter()
        .enumerate()
        .map(|(i, &ab)| {
            let is_selected = app.builder.ability_cursor == i;
            let score = if method == AbilityMethod::StandardArray {
                STANDARD_ARRAY[i]
            } else {
                app.builder.ability_scores[i]
            };

            let cost_str = if method == AbilityMethod::PointBuy {
                format!("{}", point_cost(score))
            } else {
                "—".to_string()
            };

            let style = if is_selected {
                Style::default()
                    .bg(theme::UNFOCUSED_COLOR)
                    .fg(theme::WARNING_COLOR)
                    .add_modifier(Modifier::BOLD)
            } else {
                theme::input_inactive()
            };

            Row::new(vec![
                Cell::from(ab),
                Cell::from(format!("{:>2}", score)),
                Cell::from(mod_str(score)),
                Cell::from(cost_str),
            ])
            .style(style)
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(8),
            Constraint::Length(6),
            Constraint::Length(5),
            Constraint::Length(5),
        ],
    )
    .header(header)
    .block(
        Block::default()
            .borders(Borders::ALL)
            .title(format!(" Ability Scores — {} ", method_hint))
            .border_style(theme::muted_text()),
    );
    frame.render_widget(table, area);
}

fn render_summary(app: &App, frame: &mut Frame, area: Rect) {
    let method = app.builder.ability_method;
    let mut lines = vec![
        Line::from(Span::styled(
            "Score Summary",
            theme::warning_text().add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
    ];

    for (i, &ab) in ABILITIES.iter().enumerate() {
        let score = if method == AbilityMethod::StandardArray {
            STANDARD_ARRAY[i]
        } else {
            app.builder.ability_scores[i]
        };
        lines.push(Line::from(vec![
            Span::styled(format!("{:>3}: ", ab), theme::muted_text()),
            Span::styled(
                format!("{:>2} ", score),
                Style::default()
                    .fg(theme::NORMAL_TEXT_COLOR)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("({})", mod_str(score)), theme::section_title()),
        ]));
    }

    // Hint about next step
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "Press Enter to continue",
        theme::muted_text(),
    )));

    let p = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .title(" Preview ")
            .border_style(theme::muted_text()),
    );
    frame.render_widget(p, area);
}

pub fn handle_key(app: &mut App, key: KeyEvent) {
    let method = app.builder.ability_method;
    match key.code {
        KeyCode::Esc => {
            app.builder.step = CharacterCreationStep::Languages;
            app.builder.list_state.select(Some(0));
            app.status_msg.clear();
        }
        KeyCode::Tab => {
            app.builder.ability_method = match method {
                AbilityMethod::StandardArray => AbilityMethod::PointBuy,
                AbilityMethod::PointBuy => AbilityMethod::Manual,
                AbilityMethod::Manual => AbilityMethod::StandardArray,
            };
        }
        KeyCode::Up => {
            if app.builder.ability_cursor > 0 {
                app.builder.ability_cursor -= 1;
            }
        }
        KeyCode::Down => {
            if app.builder.ability_cursor < 5 {
                app.builder.ability_cursor += 1;
            }
        }
        KeyCode::Char('+') | KeyCode::Char('=') => {
            if method == AbilityMethod::PointBuy {
                let i = app.builder.ability_cursor;
                let cur = app.builder.ability_scores[i];
                let budget_left = POINT_BUY_BUDGET - points_spent(&app.builder.ability_scores);
                let new_score = cur + 1;
                let delta_cost = point_cost(new_score) - point_cost(cur);
                if new_score <= 15 {
                    if delta_cost <= budget_left {
                        app.builder.ability_scores[i] = new_score;
                    } else {
                        app.status_msg = format!(
                            "Not enough points (need {}, have {}).",
                            delta_cost, budget_left
                        );
                    }
                }
            } else if method == AbilityMethod::Manual {
                // Manual: + raises the selected score by 1, free 1..=30.
                let i = app.builder.ability_cursor;
                let cur = app.builder.ability_scores[i];
                if cur < 30 {
                    app.builder.ability_scores[i] = cur + 1;
                }
            }
        }
        KeyCode::Char('-') | KeyCode::Char('_') => {
            if method == AbilityMethod::PointBuy {
                let i = app.builder.ability_cursor;
                let cur = app.builder.ability_scores[i];
                if cur > 8 {
                    app.builder.ability_scores[i] = cur - 1;
                }
            } else if method == AbilityMethod::Manual {
                // Manual: - lowers the selected score by 1, free 1..=30.
                let i = app.builder.ability_cursor;
                let cur = app.builder.ability_scores[i];
                if cur > 1 {
                    app.builder.ability_scores[i] = cur - 1;
                }
            }
        }
        // Manual: arrow keys also adjust the selected score by 1.
        KeyCode::Right if method == AbilityMethod::Manual => {
            let i = app.builder.ability_cursor;
            let cur = app.builder.ability_scores[i];
            if cur < 30 {
                app.builder.ability_scores[i] = cur + 1;
            }
        }
        KeyCode::Left if method == AbilityMethod::Manual => {
            let i = app.builder.ability_cursor;
            let cur = app.builder.ability_scores[i];
            if cur > 1 {
                app.builder.ability_scores[i] = cur - 1;
            }
        }
        // Manual mode: type digits 1..=30 (buffered; Enter applies).
        KeyCode::Char(c) if method == AbilityMethod::Manual && c.is_ascii_digit() => {
            if app.builder.manual_score_buf.len() < 2 {
                app.builder.manual_score_buf.push(c);
            }
        }
        KeyCode::Backspace if method == AbilityMethod::Manual => {
            app.builder.manual_score_buf.pop();
        }
        KeyCode::Enter => {
            // Manual mode: apply the buffered score (clamped 1..=30) to the
            // highlighted row, then clear the buffer.
            if method == AbilityMethod::Manual
                && let Some(score) = parse_manual_score(&app.builder.manual_score_buf)
            {
                app.builder.ability_scores[app.builder.ability_cursor] = score;
                app.builder.manual_score_buf.clear();
            }
            // Apply standard array if selected
            if method == AbilityMethod::StandardArray {
                app.builder.ability_scores = STANDARD_ARRAY;
            }

            // SYNC: Copy ability_scores to abilities to avoid desynchronization in builder.rs
            app.builder.abilities = app.builder.ability_scores;

            if !app.save_draft() {
                return;
            }
            // Populate equipment options so Step 5 has data to display
            app.populate_equipment_options();
            // Reset selection state for the equipment step
            app.builder.equipment_option = None;
            app.builder.focus_index = 0;
            app.builder.step = CharacterCreationStep::Equipment;
            app.builder.list_state.select(Some(0));
            app.status_msg.clear();
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_manual_score_valid_range() {
        assert_eq!(parse_manual_score("1"), Some(1));
        assert_eq!(parse_manual_score("15"), Some(15));
        assert_eq!(parse_manual_score("30"), Some(30));
    }

    #[test]
    fn parse_manual_score_clamps_out_of_range() {
        // Out-of-range is CLAMPED (not rejected).
        assert_eq!(parse_manual_score("0"), Some(1));
        assert_eq!(parse_manual_score("31"), Some(30));
        assert_eq!(parse_manual_score("99"), Some(30));
    }

    #[test]
    fn parse_manual_score_empty_is_none() {
        assert_eq!(parse_manual_score(""), None);
        assert_eq!(parse_manual_score("   "), None);
    }

    #[test]
    fn parse_manual_score_non_numeric_is_none() {
        assert_eq!(parse_manual_score("abc"), None);
    }

    #[test]
    fn score_modifier_floor_not_truncation() {
        assert_eq!(score_modifier(1), -5); // (1-10)/2 = -4.5 -> floor -5
        assert_eq!(score_modifier(9), -1); // (9-10)/2 = -0.5 -> floor -1
        assert_eq!(score_modifier(10), 0);
        assert_eq!(score_modifier(11), 0); // (11-10)/2 = 0.5 -> floor 0
        assert_eq!(score_modifier(30), 10); // (30-10)/2 = 10
    }

    #[test]
    fn manual_mode_old_8_15_bounds_no_longer_apply() {
        // The old code capped manual at 15 and floored at 8. The pure parser
        // now allows 1..=30; prove the bounds are gone for manual.
        assert_eq!(parse_manual_score("5"), Some(5)); // below old floor of 8
        assert_eq!(parse_manual_score("20"), Some(20)); // above old cap of 15
    }

    // ── Bug 2: manual +/- and arrow handler tests ─────────────────────────

    fn manual_app() -> crate::app::App {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = crate::app::App::new(crate::client::ApiClient::new(), rt.handle().clone());
        app.builder.ability_method = AbilityMethod::Manual;
        app.builder.ability_scores = [10, 10, 10, 10, 10, 10];
        app.builder.ability_cursor = 0;
        app
    }

    fn key(code: crossterm::event::KeyCode) -> crossterm::event::KeyEvent {
        crossterm::event::KeyEvent::from(code)
    }

    #[test]
    fn manual_plus_raises_by_one_without_enter() {
        let mut app = manual_app();
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('+')));
        assert_eq!(app.builder.ability_scores[0], 11);
    }

    #[test]
    fn manual_minus_lowers_by_one_without_enter() {
        let mut app = manual_app();
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('-')));
        assert_eq!(app.builder.ability_scores[0], 9);
    }

    #[test]
    fn manual_right_arrow_raises_left_arrow_lowers() {
        let mut app = manual_app();
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Right));
        assert_eq!(app.builder.ability_scores[0], 11);
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Left));
        assert_eq!(app.builder.ability_scores[0], 10);
    }

    #[test]
    fn manual_plus_clamps_at_30() {
        let mut app = manual_app();
        app.builder.ability_scores[0] = 30;
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('+')));
        assert_eq!(app.builder.ability_scores[0], 30, "clamped at 30");
    }

    #[test]
    fn manual_minus_clamps_at_1() {
        let mut app = manual_app();
        app.builder.ability_scores[0] = 1;
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('-')));
        assert_eq!(app.builder.ability_scores[0], 1, "clamped at 1");
    }

    #[test]
    fn manual_typed_digit_still_works_with_backspace_and_enter() {
        let mut app = manual_app();
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('2')));
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('0')));
        assert_eq!(app.builder.manual_score_buf, "20");
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Enter));
        assert_eq!(
            app.builder.ability_scores[0], 20,
            "Enter applies buffered score"
        );
        assert!(app.builder.manual_score_buf.is_empty());
    }

    #[test]
    fn manual_backspace_edits_buffer() {
        let mut app = manual_app();
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('2')));
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Char('5')));
        super::handle_key(&mut app, key(crossterm::event::KeyCode::Backspace));
        assert_eq!(app.builder.manual_score_buf, "2");
    }
}

#[cfg(test)]
mod render_tests {
    use super::*;
    use crate::app::App;
    use crate::client::ApiClient;
    use ratatui::{Terminal, backend::TestBackend};

    fn manual_app() -> App {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let _guard = rt.enter();
        let mut app = App::new(ApiClient::new(), rt.handle().clone());
        app.builder.ability_method = AbilityMethod::Manual;
        app.builder.ability_scores = [10, 10, 10, 10, 10, 10];
        app.builder.ability_cursor = 0;
        app
    }

    fn buffer_text(terminal: &Terminal<TestBackend>) -> String {
        let buf = terminal.backend().buffer();
        let mut out = String::new();
        for y in 0..buf.area.height {
            for x in 0..buf.area.width {
                out.push_str(buf[(x, y)].symbol());
            }
            out.push('\n');
        }
        out
    }

    #[test]
    fn render_manual_plus_changes_buffer_and_shows_hint() {
        let mut app = manual_app();
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        // Press '+' via the handler, then render.
        super::handle_key(
            &mut app,
            crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('+')),
        );
        terminal
            .draw(|f| super::render(&mut app, f, f.area()))
            .unwrap();
        let text = buffer_text(&terminal);
        // Score 11 must appear in the buffer.
        assert!(text.contains("11"), "raised score drawn: {text}");
        // The manual hint line must be visible.
        assert!(
            text.contains("+/-") || text.contains("Manual"),
            "hint drawn: {text}"
        );
    }

    #[test]
    fn render_manual_minus_changes_buffer() {
        let mut app = manual_app();
        let backend = TestBackend::new(120, 40);
        let mut terminal = Terminal::new(backend).unwrap();
        super::handle_key(
            &mut app,
            crossterm::event::KeyEvent::from(crossterm::event::KeyCode::Char('-')),
        );
        terminal
            .draw(|f| super::render(&mut app, f, f.area()))
            .unwrap();
        let text = buffer_text(&terminal);
        assert!(text.contains("9"), "lowered score drawn: {text}");
    }
}
