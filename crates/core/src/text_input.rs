//! The text and cursor of a single-line text field.
//!
//! The cursor is stored as a **char-index** (not a byte offset). All mutation
//! goes through methods that keep it within bounds.

/// State for a single-line text-input field.
#[derive(Debug, Clone)]
pub struct TextInputState {
    /// The current text as a `String`.  Never mutated directly — use the
    /// helper methods so `cursor` stays in sync.
    value: String,
    /// Cursor position in **char (codepoint) units**, in the range `0..=len`.
    cursor: usize,
    /// Maximum number of **chars** allowed in `value`.  0 means unlimited.
    max_len: usize,
}

impl TextInputState {
    /// Create a new empty field with the given char limit.  Pass `0` for no
    /// limit.
    pub fn new(max_len: usize) -> Self {
        Self {
            value: String::new(),
            cursor: 0,
            max_len,
        }
    }

    /// Return the current text value.
    pub fn value(&self) -> &str {
        &self.value
    }

    /// Return the current cursor position (char index).
    #[allow(dead_code)] // used by unit tests
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    /// Overwrite the value and move the cursor to the end.  Used when
    /// restoring state from a draft or migrating an existing `String`.
    pub fn set_value(&mut self, s: &str) {
        self.value = s.to_owned();
        let len = self.value.chars().count();
        self.cursor = len;
    }

    /// Check whether the field is empty.
    pub fn is_empty(&self) -> bool {
        self.value.is_empty()
    }

    /// Return the char count (not byte length).
    pub fn char_len(&self) -> usize {
        self.value.chars().count()
    }

    // ── Internal editing helpers ──────────────────────────────────────────────

    fn chars(&self) -> Vec<char> {
        self.value.chars().collect()
    }

    fn rebuild(&mut self, chars: Vec<char>) {
        self.value = chars.iter().collect();
        // clamp cursor
        let len = self.value.chars().count();
        if self.cursor > len {
            self.cursor = len;
        }
    }

    fn at_limit(&self) -> bool {
        self.max_len > 0 && self.char_len() >= self.max_len
    }

    // ── Public editing API ────────────────────────────────────────────────────

    /// Insert `ch` at the current cursor position, unless at the limit.
    pub fn insert(&mut self, ch: char) {
        if self.at_limit() {
            return;
        }
        let mut chars = self.chars();
        chars.insert(self.cursor, ch);
        self.cursor += 1;
        self.rebuild(chars);
    }

    /// Delete the char *before* the cursor (Backspace).  No-op when `cursor == 0`.
    pub fn delete_before(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let mut chars = self.chars();
        chars.remove(self.cursor - 1);
        self.cursor -= 1;
        self.rebuild(chars);
    }

    /// Delete the char *at* the cursor (Delete key).  No-op when at the end.
    pub fn delete_at(&mut self) {
        let len = self.char_len();
        if self.cursor >= len {
            return;
        }
        let mut chars = self.chars();
        chars.remove(self.cursor);
        self.rebuild(chars);
    }

    /// Move cursor one char to the left.
    pub fn move_left(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
        }
    }

    /// Move cursor one char to the right.
    pub fn move_right(&mut self) {
        let len = self.char_len();
        if self.cursor < len {
            self.cursor += 1;
        }
    }

    /// Move cursor to the beginning.
    pub fn move_home(&mut self) {
        self.cursor = 0;
    }

    /// Move cursor to the end.
    pub fn move_end(&mut self) {
        self.cursor = self.char_len();
    }

    /// Clear the field and reset the cursor.
    pub fn clear(&mut self) {
        self.value.clear();
        self.cursor = 0;
    }

    // ── Display ───────────────────────────────────────────────────────────────

    /// Return a display string with the block cursor `█` inserted at the
    /// current cursor position (used when the field is focused).
    pub fn display_with_cursor(&self) -> String {
        let chars = self.chars();
        let (before, after) = chars.split_at(self.cursor);
        let before_str: String = before.iter().collect();
        let after_str: String = after.iter().collect();
        format!("{}█{}", before_str, after_str)
    }

    /// Same as [`display_with_cursor`] but prefixed with the two-space indent
    /// used by the inline picker search bars.
    #[allow(dead_code)] // callers live in orphaned sub-step modules (see builder/mod.rs)
    pub fn display_with_cursor_prefixed(&self) -> String {
        format!("  {}", self.display_with_cursor())
    }
}

impl std::fmt::Display for TextInputState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ti(max: usize) -> TextInputState {
        TextInputState::new(max)
    }

    // ── Basic ASCII ───────────────────────────────────────────────────────────

    #[test]
    fn insert_at_end() {
        let mut s = ti(0);
        s.insert('a');
        s.insert('b');
        s.insert('c');
        assert_eq!(s.value(), "abc");
        assert_eq!(s.cursor(), 3);
    }

    #[test]
    fn insert_at_start() {
        let mut s = ti(0);
        s.set_value("bc");
        s.move_home();
        s.insert('a');
        assert_eq!(s.value(), "abc");
        assert_eq!(s.cursor(), 1);
    }

    #[test]
    fn insert_in_middle() {
        let mut s = ti(0);
        s.set_value("ac");
        s.move_home();
        s.move_right();
        s.insert('b');
        assert_eq!(s.value(), "abc");
        assert_eq!(s.cursor(), 2);
    }

    #[test]
    fn backspace_at_start_noop() {
        let mut s = ti(0);
        s.set_value("a");
        s.move_home();
        s.delete_before(); // no-op: cursor == 0
        assert_eq!(s.value(), "a");
        assert_eq!(s.cursor(), 0);
    }

    #[test]
    fn delete_at_end_noop() {
        let mut s = ti(0);
        s.set_value("a");
        s.move_end();
        s.delete_at(); // no-op: cursor == len
        assert_eq!(s.value(), "a");
        assert_eq!(s.cursor(), 1);
    }

    #[test]
    fn backspace_removes_before_cursor() {
        let mut s = ti(0);
        s.set_value("abc");
        s.move_end();
        s.delete_before();
        assert_eq!(s.value(), "ab");
        assert_eq!(s.cursor(), 2);
    }

    #[test]
    fn delete_removes_at_cursor() {
        let mut s = ti(0);
        s.set_value("abc");
        s.move_home();
        s.delete_at();
        assert_eq!(s.value(), "bc");
        assert_eq!(s.cursor(), 0);
    }

    #[test]
    fn left_right_bounds() {
        let mut s = ti(0);
        s.set_value("ab");
        s.move_home();
        s.move_left(); // no-op
        assert_eq!(s.cursor(), 0);
        s.move_right();
        s.move_right();
        assert_eq!(s.cursor(), 2);
        s.move_right(); // no-op at end
        assert_eq!(s.cursor(), 2);
    }

    #[test]
    fn home_and_end() {
        let mut s = ti(0);
        s.set_value("hello");
        s.move_home();
        assert_eq!(s.cursor(), 0);
        s.move_end();
        assert_eq!(s.cursor(), 5);
    }

    // ── max_len ───────────────────────────────────────────────────────────────

    #[test]
    fn max_len_blocks_insert() {
        let mut s = ti(3);
        s.insert('a');
        s.insert('b');
        s.insert('c');
        s.insert('d'); // should be blocked
        assert_eq!(s.value(), "abc");
        assert_eq!(s.char_len(), 3);
    }

    #[test]
    fn max_len_zero_means_unlimited() {
        let mut s = ti(0);
        for _ in 0..200 {
            s.insert('x');
        }
        assert_eq!(s.char_len(), 200);
    }

    // ── Multi-byte (UTF-8) ────────────────────────────────────────────────────

    #[test]
    fn multibyte_insert_and_delete() {
        let mut s = ti(0);
        s.insert('é'); // 2 bytes in UTF-8
        s.insert('日'); // 3 bytes
        assert_eq!(s.value(), "é日");
        assert_eq!(s.char_len(), 2);
        assert_eq!(s.cursor(), 2);

        s.delete_before(); // remove '日'
        assert_eq!(s.value(), "é");
        assert_eq!(s.cursor(), 1);

        s.move_home();
        s.delete_at(); // remove 'é'
        assert_eq!(s.value(), "");
        assert_eq!(s.cursor(), 0);
    }

    #[test]
    fn multibyte_insert_in_middle() {
        let mut s = ti(0);
        s.set_value("é日");
        // cursor is at end (char 2); move to char 1
        s.move_home();
        s.move_right();
        s.insert('X');
        assert_eq!(s.value(), "éX日");
        assert_eq!(s.cursor(), 2);
    }

    #[test]
    fn multibyte_cursor_display() {
        let mut s = ti(0);
        s.set_value("ab");
        s.move_home();
        s.move_right();
        // cursor is between 'a' and 'b'
        let disp = s.display_with_cursor();
        assert_eq!(disp, "a█b");
    }

    #[test]
    fn cursor_display_prefixed_has_two_space_indent() {
        let mut s = ti(0);
        s.set_value("ab");
        s.move_end();
        assert_eq!(s.display_with_cursor_prefixed(), "  ab█");
    }

    #[test]
    fn multibyte_max_len_counts_chars_not_bytes() {
        let mut s = ti(2);
        s.insert('é'); // 2 bytes, 1 char
        s.insert('日'); // 3 bytes, 1 char → at limit
        s.insert('X'); // blocked
        assert_eq!(s.value(), "é日");
        assert_eq!(s.char_len(), 2);
    }

    // ── set_value ─────────────────────────────────────────────────────────────

    #[test]
    fn set_value_positions_cursor_at_end() {
        let mut s = ti(0);
        s.set_value("hello");
        assert_eq!(s.cursor(), 5);
    }

    #[test]
    fn clear() {
        let mut s = ti(0);
        s.set_value("hello");
        s.clear();
        assert!(s.is_empty());
        assert_eq!(s.cursor(), 0);
    }
}
