use crossterm::event::KeyCode;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

use crate::app::{App, Click};
use crate::ui::fx::hp_bar;

pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let character = match &app.active_character {
        Some(c) => c,
        None => return,
    };

    let chunks = Layout::vertical([
        Constraint::Length(4), // combat bar (AC / Init / Speed / HP / Hit Dice)
        Constraint::Length(4), // HP detail + Inspiration + Death saves
        Constraint::Length(1), // abilities header
        Constraint::Min(3),    // abilities 2-column grid (3 rows each)
        Constraint::Length(1), // saves header
        Constraint::Length(1), // saves
        Constraint::Length(1), // senses header
        Constraint::Length(3), // senses
        Constraint::Length(1), // conditions header
        Constraint::Min(1),    // conditions
    ])
    .split(area);

    let dex_mod = crate::models::rules::ability_modifier(character.dexterity);

    let ac = app.calc_ac(dex_mod);

    let initiative = app.initiative();
    let mut init_text = crate::models::rules::format_modifier(initiative.modifier);
    if initiative.advantage {
        init_text.push_str(" adv");
    }

    let speed = app.speed();

    // The marked die is the one `h` spends; with a single type there is no choice.
    let hit_dice = app.hit_dice();
    let hd_str = hit_dice
        .iter()
        .enumerate()
        .map(|(i, (die, total, used))| {
            let mark = if hit_dice.len() > 1 && i == app.hit_die_selected {
                "▸"
            } else {
                ""
            };
            format!("{mark}{}/{total} d{die}", total - used)
        })
        .collect::<Vec<_>>()
        .join(" ");

    // ── Combat Bar ──────────────────────────────────────────────────────────
    let combat_cols = Layout::horizontal([
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
        Constraint::Ratio(1, 4),
    ])
    .split(chunks[0]);

    let stat_style = Style::default()
        .fg(Color::White)
        .add_modifier(Modifier::BOLD);
    let label_style = Style::default().fg(Color::DarkGray);

    for (i, (label, value)) in [
        ("  AC", format!("{ac}")),
        ("  INIT", init_text),
        ("  SPEED", format!("{speed} ft")),
        ("  HIT DICE", hd_str),
    ]
    .iter()
    .enumerate()
    {
        let block = Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray));
        let inner = block.inner(combat_cols[i]);
        frame.render_widget(block, combat_cols[i]);
        let para = Paragraph::new(vec![
            Line::from(Span::styled(label.to_string(), label_style)),
            Line::from(Span::styled(value.to_string(), stat_style)),
        ]);
        frame.render_widget(para, inner);
    }
    app.mouse.add(combat_cols[1], Click::Initiative);
    app.mouse.add(combat_cols[3], Click::HitDice);

    // ── HP + Inspiration + Death Saves ───────────────────────────────────────
    let hp_row = Layout::horizontal([
        Constraint::Percentage(50),
        Constraint::Percentage(25),
        Constraint::Percentage(25),
    ])
    .split(chunks[1]);

    // HP block
    let hp_color = if character.current_hp <= character.max_hp / 4 {
        Color::Red
    } else if character.current_hp <= character.max_hp / 2 {
        Color::Yellow
    } else {
        Color::Green
    };
    let hp_text = if character.temp_hp > 0 {
        format!(
            "{}/{} (+{} temp)",
            character.current_hp, character.max_hp, character.temp_hp
        )
    } else {
        format!("{}/{}", character.current_hp, character.max_hp)
    };
    let hp_block = Block::default()
        .borders(Borders::ALL)
        .title(Span::styled(" HP [-/+] ", label_style))
        .border_style(Style::default().fg(Color::DarkGray));
    let hp_inner = hp_block.inner(hp_row[0]);
    frame.render_widget(hp_block, hp_row[0]);
    frame.render_widget(
        Paragraph::new(Span::styled(
            format!("  {hp_text}"),
            Style::default().fg(hp_color).add_modifier(Modifier::BOLD),
        )),
        hp_inner,
    );
    if hp_inner.height > 1 && hp_inner.width > 4 {
        let bar = Rect::new(hp_inner.x + 2, hp_inner.y + 1, hp_inner.width - 4, 1);
        let part = character.current_hp as f32 / character.max_hp.max(1) as f32;
        hp_bar(frame.buffer_mut(), bar, part.clamp(0.0, 1.0), hp_color);
        app.mouse.hp_bar.set(Some(bar));
    }
    app.mouse.add(hp_row[0], Click::Hp);

    // Inspiration block
    let insp_color = if character.inspiration {
        Color::Yellow
    } else {
        Color::DarkGray
    };
    let insp_text = if character.inspiration {
        "★ INSPIRED"
    } else {
        "☆ No Insp."
    };
    let insp_block = Block::default()
        .borders(Borders::ALL)
        .title(Span::styled(" Inspiration [i] ", label_style))
        .border_style(Style::default().fg(Color::DarkGray));
    let insp_inner = insp_block.inner(hp_row[1]);
    frame.render_widget(insp_block, hp_row[1]);
    frame.render_widget(
        Paragraph::new(Span::styled(
            format!("  {insp_text}"),
            Style::default().fg(insp_color).add_modifier(Modifier::BOLD),
        )),
        insp_inner,
    );
    app.mouse.add(hp_row[1], Click::Key(KeyCode::Char('i')));

    // Death saves block — 6 dots: ● ● ● (green saves)  ● ● ● (red fails)
    let dead = character.current_hp == 0;
    let ds_block = Block::default()
        .borders(Borders::ALL)
        .title(Span::styled(" Death Saves ", label_style))
        .border_style(Style::default().fg(if dead { Color::Red } else { Color::DarkGray }));
    let ds_inner = ds_block.inner(hp_row[2]);
    frame.render_widget(ds_block, hp_row[2]);

    let mut dot_spans: Vec<Span> = vec![Span::raw(" ")];
    // 3 save dots (green)
    for i in 0..3u8 {
        let dot = if i < app.death_saves_success {
            "● "
        } else {
            "○ "
        };
        dot_spans.push(Span::styled(dot, Style::default().fg(Color::Green)));
    }
    dot_spans.push(Span::styled(" | ", Style::default().fg(Color::DarkGray)));
    // 3 fail dots (red)
    for i in 0..3u8 {
        let dot = if i < app.death_saves_fail {
            "● "
        } else {
            "○ "
        };
        dot_spans.push(Span::styled(dot, Style::default().fg(Color::Red)));
    }

    let label_line = Line::from(vec![
        Span::styled(" [s]✓ saves  ", Style::default().fg(Color::Green)),
        Span::styled("[d]✗ fails", Style::default().fg(Color::Red)),
    ]);

    frame.render_widget(
        Paragraph::new(vec![Line::from(dot_spans), label_line]),
        ds_inner,
    );
    app.mouse.add(hp_row[2], Click::DeathSave);
    app.mouse.add_brackets(frame.buffer_mut(), ds_inner);

    // ── Abilities ────────────────────────────────────────────────────────────
    let abilities_header = Paragraph::new(Span::styled(
        "  ABILITIES",
        Style::default()
            .fg(Color::DarkGray)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(abilities_header, chunks[2]);

    let scores = [
        ("STR", character.strength),
        ("DEX", character.dexterity),
        ("CON", character.constitution),
        ("INT", character.intelligence),
        ("WIS", character.wisdom),
        ("CHA", character.charisma),
    ];

    // Render abilities in 2 columns: STR/DEX/CON on left, INT/WIS/CHA on right
    let ability_cols = Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(chunks[3]);

    for col in 0..2 {
        let col_scores = &scores[col * 3..(col + 1) * 3];
        let lines: Vec<Line> = col_scores
            .iter()
            .map(|(name, score)| {
                let m = crate::models::rules::ability_modifier(*score);
                let sign = if m >= 0 { "+" } else { "" };
                Line::from(vec![
                    Span::styled(
                        format!("  {name:<3}  "),
                        Style::default().fg(Color::DarkGray),
                    ),
                    Span::styled(
                        format!("{score:<2}"),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Span::styled(
                        format!("  ({}{m} mod)", sign),
                        Style::default().fg(Color::DarkGray),
                    ),
                ])
            })
            .collect();
        frame.render_widget(Paragraph::new(lines), ability_cols[col]);
        app.mouse.add_rows(ability_cols[col], 0, 3, None, |i| {
            Click::Ability(col * 3 + i)
        });
    }

    // ── Saving Throws ────────────────────────────────────────────────────────
    let saves_header = Paragraph::new(Span::styled(
        if app.editing_proficiencies {
            "  SAVING THROWS (EDITING)"
        } else {
            "  SAVING THROWS [p edit]"
        },
        Style::default()
            .fg(if app.editing_proficiencies {
                Color::Yellow
            } else {
                Color::Cyan
            })
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(saves_header, chunks[4]);
    app.mouse.add(chunks[4], Click::Key(KeyCode::Char('p')));

    let save_spans: Vec<Span> = scores
        .iter()
        .enumerate()
        .flat_map(|(idx, (name, _score))| {
            let (is_prof, is_exp, total) = app.saving_throw(character, name);

            let color = if is_exp {
                Color::Yellow
            } else if is_prof {
                Color::Green
            } else {
                Color::White
            };

            let marker = if is_exp {
                "★"
            } else if is_prof {
                "●"
            } else {
                " "
            };

            let is_selected = app.editing_proficiencies && app.selected_ability_idx == idx;
            let mut style = Style::default().fg(color);
            if is_selected {
                style = style
                    .bg(Color::Rgb(50, 50, 80))
                    .add_modifier(Modifier::UNDERLINED);
            }

            vec![Span::styled(
                format!(
                    " {marker}{name} {} ",
                    crate::models::rules::format_modifier(total)
                ),
                style,
            )]
        })
        .collect();

    let spots: Vec<_> = save_spans
        .iter()
        .enumerate()
        .map(|(i, span)| (span.width(), Some(Click::Save(i))))
        .collect();
    app.mouse.add_line(chunks[5], spots);
    let saves_line = Paragraph::new(Line::from(save_spans));
    frame.render_widget(saves_line, chunks[5]);

    // ── Senses ───────────────────────────────────────────────────────────────
    let senses_header = Paragraph::new(Span::styled(
        "  SENSES",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(senses_header, chunks[6]);

    // Passive Perception: 10 + WIS mod + prof bonus if proficient in Perception
    let (perc_prof, _, perc_mod) = app.skill_check(character, "perception", "wis");
    let (invest_prof, _, invest_mod) = app.skill_check(character, "investigation", "int");
    let (insight_prof, _, insight_mod) = app.skill_check(character, "insight", "wis");

    // Check observant feat
    let has_observant = app.char_feats.iter().any(|cf| {
        app.all_feats
            .iter()
            .find(|f| f.id == cf.feat_id)
            .map(|f| f.name.eq_ignore_ascii_case("observant"))
            .unwrap_or(false)
    });
    let observant_bonus = if has_observant { 5 } else { 0 };

    let passive_perception = 10 + perc_mod + observant_bonus;
    let passive_insight = 10 + insight_mod;
    let passive_investigation = 10 + invest_mod + observant_bonus;

    let senses_text = Paragraph::new(vec![
        Line::from(vec![
            Span::styled("  Passive Perception:    ", label_style),
            Span::styled(
                format!("{passive_perception}"),
                Style::default().fg(Color::White),
            ),
            if perc_prof {
                Span::styled("  (proficient)", Style::default().fg(Color::Green))
            } else {
                Span::raw("")
            },
        ]),
        Line::from(vec![
            Span::styled("  Passive Insight:       ", label_style),
            Span::styled(
                format!("{passive_insight}"),
                Style::default().fg(Color::White),
            ),
            if insight_prof {
                Span::styled("  (proficient)", Style::default().fg(Color::Green))
            } else {
                Span::raw("")
            },
        ]),
        Line::from(vec![
            Span::styled("  Passive Investigation: ", label_style),
            Span::styled(
                format!("{passive_investigation}"),
                Style::default().fg(Color::White),
            ),
            if invest_prof {
                Span::styled("  (proficient)", Style::default().fg(Color::Green))
            } else {
                Span::raw("")
            },
        ]),
    ]);
    frame.render_widget(senses_text, chunks[7]);

    // ── Conditions ───────────────────────────────────────────────────────────
    let cond_header = Paragraph::new(Span::styled(
        "  CONDITIONS  [c toggle]",
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    ));
    frame.render_widget(cond_header, chunks[8]);

    let cond_text = if app.conditions.is_empty() {
        Paragraph::new(Span::styled("  None", Style::default().fg(Color::DarkGray)))
    } else {
        let spans: Vec<Span> = app
            .conditions
            .iter()
            .flat_map(|c| {
                [Span::styled(
                    format!("  ⚠ {c}"),
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                )]
            })
            .collect();
        Paragraph::new(Line::from(spans))
    };
    frame.render_widget(cond_text, chunks[9]);
    for area in [chunks[8], chunks[9]] {
        let first_line = Rect { height: 1, ..area }.intersection(area);
        app.mouse.add(first_line, Click::Key(KeyCode::Char('c')));
    }
}
