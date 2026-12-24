//! Shapes and large letters made of half blocks.
//!
//! A cell is one pixel wide and two pixels high, which makes pixels about
//! square. Only the terminal's own colors are used and the background stays as
//! it is, so this looks right in light and in transparent terminals too.

use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::Color,
};

/// Height of a letter in pixels, before scaling.
pub const LETTER_HEIGHT: i32 = 7;
/// From one letter to the next.
pub const LETTER_STEP: i32 = 6;

pub struct Pixels {
    width: i32,
    height: i32,
    colors: Vec<Option<Color>>,
}

impl Pixels {
    pub fn new(area: Rect) -> Self {
        let (width, height) = (i32::from(area.width), i32::from(area.height) * 2);
        Self {
            width,
            height,
            colors: vec![None; (width * height) as usize],
        }
    }

    pub fn set(&mut self, x: i32, y: i32, color: Color) {
        if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
            self.colors[(y * self.width + x) as usize] = Some(color);
        }
    }

    /// A diamond, for sparks and splinters.
    pub fn diamond(&mut self, (cx, cy): (f32, f32), radius: f32, color: Color) {
        let reach = radius.ceil() as i32;
        let (x, y) = (cx.round() as i32, cy.round() as i32);
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                if ((dx.abs() + dy.abs()) as f32) < radius {
                    self.set(x + dx, y + dy, color);
                }
            }
        }
    }

    /// A line that is `width` pixels thick in the middle and pointed at both ends.
    pub fn slash(&mut self, from: (f32, f32), to: (f32, f32), width: f32, color: Color) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy);
        if length < 1.0 {
            return;
        }
        let across = (-dy / length, dx / length);
        // Two steps a pixel leave no holes.
        for i in 0..=(length * 2.0) as i32 {
            let t = (i as f32 / 2.0 / length).min(1.0);
            let half = width / 2.0 * (1.0 - (2.0 * t - 1.0).powi(2));
            for j in (-half * 2.0) as i32..=(half * 2.0) as i32 {
                let off = j as f32 / 2.0;
                let x = from.0 + dx * t + across.0 * off;
                let y = from.1 + dy * t + across.1 * off;
                self.set(x.round() as i32, y.round() as i32, color);
            }
        }
    }

    /// A letter with its upper left corner at (x, y). `color` gets the pixel's
    /// distance from the left edge.
    pub fn letter(
        &mut self,
        letter: char,
        (x, y): (i32, i32),
        scale: i32,
        color: impl Fn(i32) -> Color,
    ) {
        for (row, bits) in glyph(letter).iter().enumerate() {
            for column in (0..5).filter(|c| bits & (16 >> c) != 0) {
                for py in 0..scale {
                    for px in 0..scale {
                        let dx = column * scale + px;
                        self.set(x + dx, y + row as i32 * scale + py, color(dx));
                    }
                }
            }
        }
    }

    /// Put the pixels over what is in `buf`.
    pub fn draw(&self, buf: &mut Buffer) {
        let area = buf.area;
        for (i, y) in (area.top()..area.bottom()).enumerate() {
            for (j, x) in (area.left()..area.right()).enumerate() {
                let at = 2 * i * self.width as usize + j;
                let (upper, lower) = (self.colors[at], self.colors[at + self.width as usize]);
                let (symbol, fg, bg) = match (upper, lower) {
                    (None, None) => continue,
                    (Some(a), Some(b)) if a == b => ("█", a, None),
                    (Some(a), Some(b)) => ("▀", a, Some(b)),
                    (Some(a), None) => ("▀", a, None),
                    (None, Some(b)) => ("▄", b, None),
                };
                let cell = &mut buf[(x, y)];
                let behind = cell.bg;
                *cell = Cell::default();
                cell.set_symbol(symbol)
                    .set_fg(fg)
                    .set_bg(bg.unwrap_or(behind));
            }
        }
    }
}

/// Five pixels a row, the leftmost in the highest bit.
fn glyph(letter: char) -> [u8; 7] {
    match letter {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_letter_of_the_banners_has_a_shape() {
        for letter in "CRITICALFUMBLE0123456789+-".chars() {
            assert_ne!(glyph(letter), [0; 7], "{letter}");
        }
    }

    #[test]
    fn a_cell_shows_its_two_pixels() {
        let mut buf = Buffer::with_lines(["abcd"]);
        let mut pixels = Pixels::new(buf.area);
        pixels.set(0, 0, Color::Red);
        pixels.set(1, 1, Color::Red);
        pixels.set(2, 0, Color::Red);
        pixels.set(2, 1, Color::Red);
        // Outside the screen, so left out.
        pixels.set(-1, 0, Color::Red);
        pixels.set(0, 2, Color::Red);
        pixels.draw(&mut buf);
        let shown: String = (0..4).map(|x| buf[(x, 0)].symbol()).collect();
        assert_eq!(shown, "▀▄█d");
    }
}
