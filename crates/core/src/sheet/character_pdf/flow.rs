//! Text that runs through columns and on to the next page.

use std::collections::VecDeque;

use crate::pdf::{Font, Page, Style, wrap};

/// From one baseline to the next, for a font size of 1.
const LEADING: f32 = 1.17;

#[derive(Debug, Clone, PartialEq)]
struct Line {
    text: String,
    font: Font,
    /// It names what follows, so it does not stay behind at the end of a column.
    leads: bool,
}

/// Lines of one width.
#[derive(Debug, Clone)]
pub struct Flow {
    lines: VecDeque<Line>,
    size: f32,
    width: f32,
}

/// Where the lines of a column go.
#[derive(Debug, Clone, Copy)]
pub struct Column {
    pub x: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Flow {
    pub fn new(size: f32, width: f32) -> Self {
        Self {
            lines: VecDeque::new(),
            size,
            width,
        }
    }

    fn add(&mut self, text: &str, font: Font, leads: bool) {
        let lines = wrap(text, font, self.size, self.width);
        self.lines
            .extend(lines.into_iter().map(|text| Line { text, font, leads }));
    }

    pub fn text(&mut self, text: &str) {
        self.add(text, Font::Regular, false);
    }

    pub fn name(&mut self, text: &str) {
        self.add(text, Font::Bold, true);
    }

    pub fn title(&mut self, text: &str) {
        self.add(
            &format!("=== {} ===", text.to_uppercase()),
            Font::Bold,
            true,
        );
    }

    /// A title with more space before it.
    pub fn section(&mut self, text: &str) {
        self.gap();
        self.gap();
        self.title(text);
    }

    /// An empty line, except at the beginning.
    pub fn gap(&mut self) {
        if !self.lines.is_empty() {
            self.lines.push_back(Line {
                text: String::new(),
                font: Font::Regular,
                leads: true,
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }

    /// Fill the columns and keep what does not fit. Without a page it only
    /// takes the lines away.
    pub fn pour(&mut self, mut page: Option<&mut Page>, columns: &[Column]) {
        let leading = self.size * LEADING;
        for column in columns {
            let rows = ((column.bottom - column.top) / leading + 0.01).max(1.0) as usize;
            while self.lines.front().is_some_and(|line| line.text.is_empty()) {
                self.lines.pop_front();
            }
            let mut count = rows.min(self.lines.len());
            if count < self.lines.len() {
                let kept = (0..count).rev().find(|i| !self.lines[*i].leads);
                count = kept.map_or(count, |last| last + 1);
            }
            for (row, line) in self.lines.drain(..count).enumerate() {
                if let Some(page) = &mut page {
                    let style = Style {
                        font: line.font,
                        ..Style::new(self.size)
                    };
                    let y = column.top + self.size + row as f32 * leading;
                    page.text(column.x, y, style, &line.text);
                }
            }
        }
    }

    /// Whether everything finds a place in the columns.
    pub fn fits(&self, columns: &[Column]) -> bool {
        let mut rest = self.clone();
        rest.pour(None, columns);
        rest.is_empty()
    }
}

/// The largest size, down to `smallest`, at which a text fits in a column.
pub fn largest(sizes: (f32, f32), width: f32, column: Column, fill: impl Fn(&mut Flow)) -> Flow {
    let (mut size, smallest) = sizes;
    loop {
        let mut flow = Flow::new(size, width);
        fill(&mut flow);
        if size <= smallest || flow.fits(&[column]) {
            return flow;
        }
        size -= 0.5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn column(rows: usize) -> Column {
        Column {
            x: 0.0,
            top: 0.0,
            bottom: 10.0 * LEADING * rows as f32,
        }
    }

    #[test]
    fn a_name_stays_with_its_text() {
        let mut flow = Flow::new(10.0, 500.0);
        for name in ["One", "Two"] {
            flow.gap();
            flow.name(name);
            flow.text("Its text.");
        }
        assert_eq!(flow.lines.len(), 5);
        assert!(flow.fits(&[column(5)]));
        // The fourth row would be the name of the second one.
        flow.pour(None, &[column(4)]);
        assert_eq!(flow.lines.len(), 3);
        // The gap before it is not worth a row at the top of a column.
        assert!(flow.fits(&[column(2)]));
    }

    #[test]
    fn a_column_of_names_does_not_wait_for_ever() {
        let mut flow = Flow::new(10.0, 500.0);
        (0..5).for_each(|_| flow.name("Name"));
        flow.pour(None, &[column(2)]);
        assert_eq!(flow.lines.len(), 3);
    }
}
