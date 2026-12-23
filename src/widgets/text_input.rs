//! Single-line text-input widget.
//!
//! ## Design
//! - The cursor is stored as a **char-index** (not a byte offset).  All
//!   mutation goes through helper methods that keep `cursor` within bounds.
//! - UTF-8 multi-byte characters (e.g. `é`, `日`) are handled correctly
//!   because we convert to `Vec<char>` for editing and `collect::<String>()`
//!   on the way out.
//! - `render_text_input` draws the field with a visible block cursor (`█`)
//!   appended at the insertion point.
//!
//! ## Example
//! ```ignore
//! use crate::widgets::text_input::{TextInputState, handle_text_input_key, render_text_input};
//!
//! let mut state = TextInputState::new(60);
//! // …in handle_key:
//! if handle_text_input_key(&mut state, key) { return; }
//! // …in render:
//! render_text_input(frame, area, &state, "Name", "(type here)", is_focused);
//! ```

use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    style::Modifier,
    widgets::{Block, Borders, Paragraph},
};

use crate::theme::{input_active, input_inactive, muted_text, pane_border};
pub use adventure_sheet_core::text_input::TextInputState;

// ── Key handler ───────────────────────────────────────────────────────────────

/// Handle a key event for a `TextInputState`.
///
/// Returns `true` if the event was consumed (caller should **not** process it
/// further); `false` if the key is not a text-editing key and the caller
/// should handle it (e.g. Tab / Enter for focus movement).
pub fn handle_text_input_key(state: &mut TextInputState, key: KeyEvent) -> bool {
    match key.code {
        KeyCode::Char(c) => {
            state.insert(c);
            true
        }
        KeyCode::Backspace => {
            state.delete_before();
            true
        }
        KeyCode::Delete => {
            state.delete_at();
            true
        }
        KeyCode::Left => {
            state.move_left();
            true
        }
        KeyCode::Right => {
            state.move_right();
            true
        }
        KeyCode::Home => {
            state.move_home();
            true
        }
        KeyCode::End => {
            state.move_end();
            true
        }
        _ => false,
    }
}

// ── Renderer ──────────────────────────────────────────────────────────────────

/// Draw a single-line text-input widget into `area`.
///
/// - When `is_focused` is true, the cursor character is shown and the border
///   uses `focus_border()`.
/// - When the field is empty and unfocused, `placeholder` is shown in muted
///   style.
pub fn render_text_input(
    frame: &mut Frame,
    area: Rect,
    state: &TextInputState,
    title: &str,
    placeholder: &str,
    is_focused: bool,
) {
    let (display_text, text_style) = if is_focused {
        (
            state.display_with_cursor(),
            input_active().add_modifier(Modifier::BOLD),
        )
    } else if state.is_empty() {
        (placeholder.to_owned(), muted_text())
    } else {
        (state.value().to_owned(), input_inactive())
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .title(format!(" {title} "))
        .border_style(pane_border(is_focused));

    let p = Paragraph::new(display_text).block(block).style(text_style);

    frame.render_widget(p, area);
}

// ── Display ──────────────────────────────────────────────────────────────────
