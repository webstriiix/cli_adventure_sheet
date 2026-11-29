use crate::app::App;
use crate::theme;
use crate::widgets::text_input::{handle_text_input_key, render_text_input};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Borders, Paragraph, Wrap},
};

/// Step 1 UI: Character Name & Personality input.
///
/// Name is required and is this step's single editable field.  Personality is
/// edited on the Background step (and optionally here in a later phase).  Both
/// use the shared `TextInputState`, so backspace/delete/cursor movement work
/// identically to every other builder text field.
pub fn render(app: &App, frame: &mut Frame, area: Rect) {
    let chunks = Layout::vertical([
        Constraint::Length(3), // Title / header
        Constraint::Length(3), // Character Name
        Constraint::Length(5), // Personality / Backstory
        Constraint::Min(0),    // Instructions / breadcrumb
    ])
    .margin(1)
    .split(area);

    // Header
    let header_text = "Character Builder — Step 1: Name & Personality  (1 / 7)";
    let header = Paragraph::new(header_text)
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Step 1 — Identity ")
                .border_style(theme::section_title()),
        )
        .style(theme::section_title());
    frame.render_widget(header, chunks[0]);

    // Character Name (focused in this step)
    render_text_input(
        frame,
        chunks[1],
        &app.builder.name,
        "Character Name *",
        "(empty — required)",
        true,
    );

    // Personality / Backstory (read-only here; edited on Background step)
    let per_display = if app.builder.trait_text.is_empty() {
        "(optional — personality trait, ideal, bond, or flaw)".to_string()
    } else {
        app.builder.trait_text.value().to_owned()
    };
    let personality_p = Paragraph::new(per_display.as_str())
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Personality / Backstory (Optional) ")
                .border_style(theme::unfocused_border()),
        )
        .style(theme::normal_text())
        .wrap(Wrap { trim: true });
    frame.render_widget(personality_p, chunks[2]);

    // Instructions / Breadcrumb
    let breadcrumb = "Type name, press ENTER to proceed to Step 2 (Class). Backspace/Delete edit. Left/Right/Home/End move the cursor.";
    let instruction = Paragraph::new(breadcrumb)
        .style(theme::muted_text())
        .wrap(Wrap { trim: true });
    frame.render_widget(instruction, chunks[3]);
}

pub fn handle_key(app: &mut App, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Enter => {
            // Name validation happens in the builder event handler on transition.
            true
        }
        KeyCode::Esc => false,
        // Everything else edits the name field (this step's single input)
        _ => handle_text_input_key(&mut app.builder.name, key),
    }
}
