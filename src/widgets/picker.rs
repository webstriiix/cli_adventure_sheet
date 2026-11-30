//! Shared Picker widget: a searchable list + detail pane used by the
//! character-builder steps (Background, Species, and later phases).
//!
//! ## Layout
//! Reuses [`crate::ui::builder::widgets::split_builder_layout`]: the left
//! column holds the search bar and the filtered list; the right column is the
//! detail pane for the highlighted item. All styling comes from
//! [`crate::theme`] — no raw `Color::` in this file.
//!
//! ## Keys
//! Typing, Backspace/Delete/Left/Right go to the search box (via
//! [`TextInputState`]). Up/Down move the highlight. PageUp/PageDown scroll
//! the detail pane. Enter confirms the highlighted item (single-select) or
//! finishes (multi-select). Space toggles in multi mode, respecting
//! `max_select`. Esc cancels.
//!
//! Letters intentionally do NOT navigate the list — they go to search.

use crate::theme;
use crate::ui::builder::widgets::split_builder_layout;
use crate::widgets::text_input::{TextInputState, handle_text_input_key};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{List, ListItem, Paragraph, Wrap},
};

// ── Data model ────────────────────────────────────────────────────────────────

/// One selectable row in a Picker.
#[derive(Debug, Clone)]
pub struct PickerItem {
    /// Stable identity used by `selected` (e.g. background id as string).
    pub key: String,
    /// Primary display label (searchable).
    pub label: String,
    /// Optional trailing badge, e.g. `[XPHB]` or `[+Feat]`.
    pub badge: Option<String>,
    /// Detail lines shown in the right pane for the highlighted item.
    pub detail: Vec<Line<'static>>,
}

impl PickerItem {
    /// Convenience constructor for a label-only item.
    pub fn new(key: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            label: label.into(),
            badge: None,
            detail: Vec::new(),
        }
    }
}

/// What happened after handling a key in a Picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PickerEvent {
    /// Nothing to do; the key was consumed by the picker.
    None,
    /// Single-select confirm of the highlighted item.
    Confirmed(String),
    /// Multi-select toggle of the highlighted item.
    Toggled(String),
    /// Esc — caller should close/leave the picker.
    Cancelled,
}

/// State for one Picker instance.
#[derive(Debug, Clone)]
pub struct PickerState {
    /// Search text (shared `TextInputState`).
    pub search: TextInputState,
    /// Ratatui list state driving the highlighted row.
    pub list_state: ratatui::widgets::ListState,
    /// Multi-select mode (Space toggles; Enter finishes).
    pub multi_select: bool,
    /// Maximum selections in multi mode; `0` means unlimited.
    pub max_select: usize,
    /// Selected keys (multi mode).
    pub selected: Vec<String>,
    /// Scroll offset of the detail pane.
    pub detail_scroll: u16,
}

impl PickerState {
    /// Create a picker state. `max_len` is the search-box char limit (0 = unlimited).
    pub fn new(multi_select: bool, max_select: usize) -> Self {
        Self {
            search: TextInputState::new(0),
            list_state: ratatui::widgets::ListState::default().with_selected(Some(0)),
            multi_select,
            max_select,
            selected: Vec::new(),
            detail_scroll: 0,
        }
    }

    /// Reset search, cursor, detail scroll (keeps `selected` — callers decide).
    #[allow(dead_code)] // used when a step reopens its picker fresh
    pub fn reset(&mut self) {
        self.search.clear();
        self.list_state.select(Some(0));
        self.detail_scroll = 0;
    }

    /// Filter `items` case-insensitively on `label` and return the indices of
    /// the matches into the original slice.
    pub fn filtered_indices(&self, items: &[PickerItem]) -> Vec<usize> {
        let q = self.search.value().to_lowercase();
        items
            .iter()
            .enumerate()
            .filter(|(_, it)| q.is_empty() || it.label.to_lowercase().contains(&q))
            .map(|(i, _)| i)
            .collect()
    }

    /// Clamp the highlighted row into the current filtered range.
    pub fn clamp(&mut self, items: &[PickerItem]) {
        let len = self.filtered_indices(items).len();
        if len == 0 {
            self.list_state.select(None);
        } else {
            let cur = self.list_state.selected().unwrap_or(0).min(len - 1);
            self.list_state.select(Some(cur));
        }
    }

    /// The highlighted key, if any.
    pub fn selected_key(&self, items: &[PickerItem]) -> Option<String> {
        let idx = self.list_state.selected()?;
        let fi = self.filtered_indices(items);
        let orig = fi.get(idx)?;
        items.get(*orig).map(|it| it.key.clone())
    }
}

// ── Key handling ──────────────────────────────────────────────────────────────

/// Handle a key for the picker. `items` must be the FULL item list; filtering
/// happens inside. Returns the resulting [`PickerEvent`].
pub fn handle_picker_key(
    state: &mut PickerState,
    key: KeyEvent,
    items: &[PickerItem],
) -> PickerEvent {
    match key.code {
        KeyCode::Esc => PickerEvent::Cancelled,

        // Space toggles in multi mode — must be matched BEFORE the generic
        // Char(_) arm, which would otherwise insert a space into the search.
        KeyCode::Char(' ') if state.multi_select => {
            if let Some(key) = state.selected_key(items) {
                if let Some(pos) = state.selected.iter().position(|k| k == &key) {
                    state.selected.remove(pos);
                    return PickerEvent::Toggled(key);
                }
                if state.max_select == 0 || state.selected.len() < state.max_select {
                    state.selected.push(key.clone());
                    return PickerEvent::Toggled(key);
                }
            }
            PickerEvent::None
        }

        // Search-box editing keys
        KeyCode::Char(_)
        | KeyCode::Backspace
        | KeyCode::Delete
        | KeyCode::Left
        | KeyCode::Right
        | KeyCode::Home
        | KeyCode::End => {
            if handle_text_input_key(&mut state.search, key) {
                // Filter changed → clamp the highlight and reset detail scroll.
                state.clamp(items);
                state.detail_scroll = 0;
            }
            PickerEvent::None
        }

        KeyCode::Up => {
            let len = state.filtered_indices(items).len();
            if len > 0 {
                let cur = state.list_state.selected().unwrap_or(0);
                let next = if cur > 0 { cur - 1 } else { len - 1 };
                state.list_state.select(Some(next));
            }
            PickerEvent::None
        }

        KeyCode::Down => {
            let len = state.filtered_indices(items).len();
            if len > 0 {
                let cur = state.list_state.selected().unwrap_or(0);
                let next = if cur + 1 < len { cur + 1 } else { 0 };
                state.list_state.select(Some(next));
            }
            PickerEvent::None
        }

        KeyCode::PageUp => {
            state.detail_scroll = state.detail_scroll.saturating_sub(3);
            PickerEvent::None
        }

        KeyCode::PageDown => {
            state.detail_scroll = state.detail_scroll.saturating_add(3);
            PickerEvent::None
        }

        KeyCode::Enter => match state.selected_key(items) {
            Some(key) => {
                if state.multi_select {
                    // In multi mode Enter finishes; caller reads `state.selected`.
                    PickerEvent::None
                } else {
                    PickerEvent::Confirmed(key)
                }
            }
            None => PickerEvent::None,
        },

        _ => PickerEvent::None,
    }
}

// ── Rendering ─────────────────────────────────────────────────────────────────

/// Titles for the two panes of a rendered Picker.
#[allow(dead_code)] // used by Phase 1c when the Class step adopts this widget
pub struct PickerTitles<'a> {
    pub list: &'a str,
    pub detail: &'a str,
}

/// Render the picker into `area` using the shared builder layout.
#[allow(dead_code)] // used by Phase 1c when the Class step adopts this widget
pub fn render_picker(
    frame: &mut Frame,
    area: Rect,
    state: &mut PickerState,
    items: &[PickerItem],
    left_focused: bool,
    right_focused: bool,
    titles: PickerTitles<'_>,
) {
    let layout = split_builder_layout(area, 40);

    // Search bar
    let search_focused = left_focused;
    let search_text = if search_focused {
        state.search.display_with_cursor()
    } else if state.search.is_empty() {
        "(type to search...)".to_string()
    } else {
        state.search.value().to_owned()
    };
    let search_p = Paragraph::new(search_text)
        .block(
            ratatui::widgets::Block::default()
                .borders(ratatui::widgets::Borders::ALL)
                .title(format!(" Search {} ", titles.list))
                .border_style(theme::pane_border(search_focused)),
        )
        .style(if search_focused {
            theme::input_active()
        } else {
            theme::muted_text()
        });
    frame.render_widget(search_p, layout.left_search);

    // Clamp + filtered list
    state.clamp(items);
    let fi = state.filtered_indices(items);
    let items_list: Vec<ListItem> = fi
        .iter()
        .enumerate()
        .map(|(display_idx, orig)| {
            let it = &items[*orig];
            let is_selected = state.selected.iter().any(|k| k == &it.key);
            let prefix = if is_selected { "✓ " } else { "  " };
            let mut spans = vec![
                Span::styled(prefix, theme::success_text()),
                Span::styled(it.label.clone(), theme::normal_text()),
            ];
            if let Some(badge) = &it.badge {
                spans.push(Span::styled(format!(" [{badge}]"), theme::muted_text()));
            }
            let style = if Some(display_idx) == state.list_state.selected() {
                theme::list_highlight()
            } else {
                theme::normal_text()
            };
            ListItem::new(Line::from(spans)).style(style)
        })
        .collect();

    let list = List::new(items_list)
        .block(
            ratatui::widgets::Block::default()
                .borders(ratatui::widgets::Borders::ALL)
                .title(format!(" {} ", titles.list))
                .border_style(theme::pane_border(left_focused)),
        )
        .highlight_style(theme::list_highlight())
        .highlight_symbol(">> ");
    frame.render_stateful_widget(list, layout.left_list, &mut state.list_state);

    // Detail pane
    let detail_lines: Vec<Line> = match state.selected_key(items) {
        Some(key) => items
            .iter()
            .find(|it| it.key == key)
            .map(|it| it.detail.clone())
            .unwrap_or_default(),
        None => vec![Line::from(Span::styled(
            "← Select an item to view details",
            theme::muted_text(),
        ))],
    };

    let detail_p = Paragraph::new(detail_lines)
        .block(
            ratatui::widgets::Block::default()
                .borders(ratatui::widgets::Borders::ALL)
                .title(format!(" {} ", titles.detail))
                .border_style(theme::pane_border(right_focused)),
        )
        .wrap(Wrap { trim: true })
        .scroll((state.detail_scroll, 0));
    frame.render_widget(detail_p, layout.right_pane);
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyCode;

    fn items() -> Vec<PickerItem> {
        vec![
            PickerItem::new("1", "Soldier"),
            PickerItem::new("2", "Sage"),
            PickerItem::new("3", "Criminal"),
        ]
    }

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::from(code)
    }

    #[test]
    fn filter_matches_substring_case_insensitive() {
        let mut st = PickerState::new(false, 0);
        for c in "sag".chars() {
            handle_picker_key(&mut st, key(KeyCode::Char(c)), &items());
        }
        let fi = st.filtered_indices(&items());
        assert_eq!(fi, vec![1]); // "Sage"
    }

    #[test]
    fn filter_empty_result_clamps_to_none() {
        let mut st = PickerState::new(false, 0);
        for c in "zzz".chars() {
            handle_picker_key(&mut st, key(KeyCode::Char(c)), &items());
        }
        st.clamp(&items());
        assert_eq!(st.list_state.selected(), None);
        assert_eq!(st.selected_key(&items()), None);
    }

    #[test]
    fn up_down_bounds_wrap() {
        let mut st = PickerState::new(false, 0);
        handle_picker_key(&mut st, key(KeyCode::Down), &items()); // 0 -> 1
        handle_picker_key(&mut st, key(KeyCode::Down), &items()); // 1 -> 2
        handle_picker_key(&mut st, key(KeyCode::Down), &items()); // 2 -> 0 (wrap)
        assert_eq!(st.list_state.selected(), Some(0));
        handle_picker_key(&mut st, key(KeyCode::Up), &items()); // 0 -> 2 (wrap)
        assert_eq!(st.list_state.selected(), Some(2));
    }

    #[test]
    fn single_select_confirm_returns_key() {
        let mut st = PickerState::new(false, 0);
        handle_picker_key(&mut st, key(KeyCode::Down), &items()); // -> Sage
        let ev = handle_picker_key(&mut st, key(KeyCode::Enter), &items());
        assert_eq!(ev, PickerEvent::Confirmed("2".to_string()));
    }

    #[test]
    fn multi_select_respects_max() {
        let mut st = PickerState::new(true, 2);
        handle_picker_key(&mut st, key(KeyCode::Char(' ')), &items()); // pick 1
        handle_picker_key(&mut st, key(KeyCode::Down), &items());
        handle_picker_key(&mut st, key(KeyCode::Char(' ')), &items()); // pick 2
        handle_picker_key(&mut st, key(KeyCode::Down), &items());
        let ev = handle_picker_key(&mut st, key(KeyCode::Char(' ')), &items()); // blocked
        assert_eq!(ev, PickerEvent::None);
        assert_eq!(st.selected, vec!["1".to_string(), "2".to_string()]);
    }

    #[test]
    fn multi_select_toggle_removes() {
        let mut st = PickerState::new(true, 0);
        handle_picker_key(&mut st, key(KeyCode::Char(' ')), &items());
        assert_eq!(st.selected, vec!["1".to_string()]);
        handle_picker_key(&mut st, key(KeyCode::Char(' ')), &items()); // toggle off
        assert!(st.selected.is_empty());
    }

    #[test]
    fn search_edit_keeps_selection_clamped() {
        let mut st = PickerState::new(false, 0);
        // move to "Criminal" (index 2)
        handle_picker_key(&mut st, key(KeyCode::Down), &items());
        handle_picker_key(&mut st, key(KeyCode::Down), &items());
        assert_eq!(st.list_state.selected(), Some(2));
        // type "sage" → filtered = [Sage], clamp moves selection to 0
        for c in "sage".chars() {
            handle_picker_key(&mut st, key(KeyCode::Char(c)), &items());
        }
        st.clamp(&items());
        assert_eq!(st.list_state.selected(), Some(0));
        assert_eq!(st.selected_key(&items()), Some("2".to_string()));
    }

    #[test]
    fn esc_cancels() {
        let mut st = PickerState::new(false, 0);
        let ev = handle_picker_key(&mut st, key(KeyCode::Esc), &items());
        assert_eq!(ev, PickerEvent::Cancelled);
    }

    #[test]
    fn detail_scroll_bounds() {
        let mut st = PickerState::new(false, 0);
        st.detail_scroll = 1;
        handle_picker_key(&mut st, key(KeyCode::PageUp), &items());
        handle_picker_key(&mut st, key(KeyCode::PageUp), &items());
        assert_eq!(st.detail_scroll, 0); // clamped at 0
        handle_picker_key(&mut st, key(KeyCode::PageDown), &items());
        handle_picker_key(&mut st, key(KeyCode::PageDown), &items());
        assert_eq!(st.detail_scroll, 6);
    }

    #[test]
    fn letters_go_to_search_not_navigation() {
        let mut st = PickerState::new(false, 0);
        handle_picker_key(&mut st, key(KeyCode::Char('a')), &items());
        // 'a' matches "Sage" and "Criminal"; selection must be a list row
        // (clamped into the filtered set), not consumed as navigation.
        assert_eq!(st.search.value(), "a");
        let fi = st.filtered_indices(&items());
        assert_eq!(fi.len(), 2);
        // move cursor down within the filtered set: navigates, not types
        handle_picker_key(&mut st, key(KeyCode::Down), &items());
        assert_eq!(st.list_state.selected(), Some(1));
    }

    #[test]
    fn letter_with_no_matches_nulls_selection() {
        let mut st = PickerState::new(false, 0);
        handle_picker_key(&mut st, key(KeyCode::Char('j')), &items());
        // 'j' matches nothing → filtered empty → clamp selects None (documented).
        assert_eq!(st.filtered_indices(&items()).len(), 0);
        assert_eq!(st.list_state.selected(), None);
    }

    #[test]
    fn backspace_clears_search_and_clamps() {
        let mut st = PickerState::new(false, 0);
        for c in "sage".chars() {
            handle_picker_key(&mut st, key(KeyCode::Char(c)), &items());
        }
        assert_eq!(st.filtered_indices(&items()).len(), 1);
        handle_picker_key(&mut st, key(KeyCode::Backspace), &items());
        handle_picker_key(&mut st, key(KeyCode::Backspace), &items());
        handle_picker_key(&mut st, key(KeyCode::Backspace), &items());
        handle_picker_key(&mut st, key(KeyCode::Backspace), &items());
        assert_eq!(st.filtered_indices(&items()).len(), 3);
        assert_eq!(st.list_state.selected(), Some(0));
    }
}
