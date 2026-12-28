//! Draws pages and writes them as a PDF.
//!
//! Text uses Helvetica, which every PDF reader has, so no font goes into the
//! file. It covers the languages of western Europe.

mod widths;

use std::io::Write;

use flate2::{Compression, write::ZlibEncoder};
use pdf_writer::{Content, Filter, Finish, Name, Pdf, Rect, Ref, Str, TextStr};
use unicode_normalization::UnicodeNormalization;

/// US Letter, in points.
pub const WIDTH: f32 = 612.0;
pub const HEIGHT: f32 = 792.0;

pub const BLACK: f32 = 0.0;
pub const WHITE: f32 = 1.0;

/// Control points this far along make a curve look like a quarter circle.
const ROUND: f32 = 0.5523;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Regular,
    Bold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// How text looks.
#[derive(Debug, Clone, Copy)]
pub struct Style {
    pub font: Font,
    pub size: f32,
    /// From black (0) to white (1).
    pub gray: f32,
    pub align: Align,
}

impl Style {
    pub const fn new(size: f32) -> Self {
        Self {
            font: Font::Regular,
            size,
            gray: BLACK,
            align: Align::Left,
        }
    }

    pub const fn bold(self) -> Self {
        Self {
            font: Font::Bold,
            ..self
        }
    }

    pub const fn gray(self, gray: f32) -> Self {
        Self { gray, ..self }
    }

    pub const fn centered(self) -> Self {
        Self {
            align: Align::Center,
            ..self
        }
    }

    pub const fn right(self) -> Self {
        Self {
            align: Align::Right,
            ..self
        }
    }
}

/// One step of an outline. The first point of an outline is always a `To`.
#[derive(Debug, Clone, Copy)]
pub enum Step {
    To(f32, f32),
    /// Two control points and the end.
    Curve([(f32, f32); 3]),
}

/// A page, with `y` growing downwards from the top.
pub struct Page {
    content: Content,
}

impl Default for Page {
    fn default() -> Self {
        Self {
            content: Content::new(),
        }
    }
}

impl Page {
    /// Write one line on the baseline `y`. `x` is its left, middle or right.
    pub fn text(&mut self, x: f32, y: f32, style: Style, text: &str) {
        if text.is_empty() {
            return;
        }
        let width = text_width(text, style.font, style.size);
        let left = match style.align {
            Align::Left => x,
            Align::Center => x - width / 2.0,
            Align::Right => x - width,
        };
        let font: &[u8] = match style.font {
            Font::Regular => b"F1",
            Font::Bold => b"F2",
        };
        self.content.set_fill_gray(style.gray);
        self.content.begin_text();
        self.content.set_font(Name(font), style.size);
        self.content.next_line(left, HEIGHT - y);
        self.content.show(Str(&encode(text)));
        self.content.end_text();
    }

    /// One line that gets smaller, and then shorter, until it fits.
    pub fn fitted(&mut self, x: f32, y: f32, width: f32, style: Style, text: &str) {
        let (size, text) = fit(text, style, width);
        self.text(x, y, Style { size, ..style }, &text);
    }

    pub fn line(&mut self, from: (f32, f32), to: (f32, f32), thickness: f32, gray: f32) {
        self.content.set_line_width(thickness);
        self.content.set_stroke_gray(gray);
        self.content.move_to(from.0, HEIGHT - from.1);
        self.content.line_to(to.0, HEIGHT - to.1);
        self.content.stroke();
    }

    /// A closed shape, filled and then outlined. A thickness of 0 is no line.
    pub fn shape(&mut self, outline: &[Step], fill: Option<f32>, thickness: f32, gray: f32) {
        for (index, step) in outline.iter().enumerate() {
            match *step {
                Step::To(x, y) if index == 0 => self.content.move_to(x, HEIGHT - y),
                Step::To(x, y) => self.content.line_to(x, HEIGHT - y),
                Step::Curve([a, b, end]) => self.content.cubic_to(
                    a.0,
                    HEIGHT - a.1,
                    b.0,
                    HEIGHT - b.1,
                    end.0,
                    HEIGHT - end.1,
                ),
            };
        }
        self.content.close_path();
        if let Some(fill) = fill {
            self.content.set_fill_gray(fill);
        }
        self.content.set_line_width(thickness);
        self.content.set_stroke_gray(gray);
        match (fill, thickness > 0.0) {
            (Some(_), true) => self.content.fill_nonzero_and_stroke(),
            (Some(_), false) => self.content.fill_nonzero(),
            (None, true) => self.content.stroke(),
            (None, false) => self.content.end_path(),
        };
    }

    pub fn ellipse(
        &mut self,
        (x, y): (f32, f32),
        (rx, ry): (f32, f32),
        fill: Option<f32>,
        thickness: f32,
        gray: f32,
    ) {
        let (kx, ky) = (rx * ROUND, ry * ROUND);
        let outline = [
            Step::To(x + rx, y),
            Step::Curve([(x + rx, y + ky), (x + kx, y + ry), (x, y + ry)]),
            Step::Curve([(x - kx, y + ry), (x - rx, y + ky), (x - rx, y)]),
            Step::Curve([(x - rx, y - ky), (x - kx, y - ry), (x, y - ry)]),
            Step::Curve([(x + kx, y - ry), (x + rx, y - ky), (x + rx, y)]),
        ];
        self.shape(&outline, fill, thickness, gray);
    }
}

/// The size, not below 5 points, and the part of `text` that fit in `width`.
fn fit(text: &str, style: Style, width: f32) -> (f32, String) {
    const SMALLEST: f32 = 5.0;
    let full = text_width(text, style.font, style.size);
    if full <= width {
        return (style.size, text.to_string());
    }
    let size = (style.size * width / full).max(SMALLEST.min(style.size));
    if text_width(text, style.font, size) <= width + 0.01 {
        return (size, text.to_string());
    }
    let mut short = text.to_string();
    while short.pop().is_some() {
        let cut = format!("{}…", short.trim_end());
        if text_width(&cut, style.font, size) <= width {
            return (size, cut);
        }
    }
    (size, String::new())
}

pub fn text_width(text: &str, font: Font, size: f32) -> f32 {
    let widths = match font {
        Font::Regular => &widths::REGULAR,
        Font::Bold => &widths::BOLD,
    };
    let bytes = encode(text);
    let total: u32 = bytes
        .iter()
        .map(|b| u32::from(widths[*b as usize - 32]))
        .sum();
    total as f32 * size / 1000.0
}

/// Break text into lines of at most `width`, at spaces where possible.
pub fn wrap(text: &str, font: Font, size: f32, width: f32) -> Vec<String> {
    let fits = |line: &str| text_width(line, font, size) <= width;
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let longer = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if fits(&longer) {
            line = longer;
            continue;
        }
        if !line.is_empty() {
            lines.push(std::mem::take(&mut line));
        }
        // A word that is longer than a line is broken anywhere.
        for c in word.chars() {
            line.push(c);
            if !fits(&line) && line.chars().count() > 1 {
                line.pop();
                lines.push(std::mem::replace(&mut line, c.to_string()));
            }
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Whether some of the text cannot be printed.
pub fn loses_letters(text: &str) -> bool {
    text.chars().any(|c| byte_of(c).is_none())
}

/// The text in the WinAnsi encoding. Letters it lacks lose their accent, and
/// become a question mark if that is not enough.
fn encode(text: &str) -> Vec<u8> {
    text.chars()
        .flat_map(|c| byte_of(c).unwrap_or(b"?"))
        .copied()
        .collect()
}

fn byte_of(c: char) -> Option<&'static [u8]> {
    /// Every byte, to borrow one from.
    static BYTES: [u8; 256] = {
        let mut bytes = [0; 256];
        let mut i = 0;
        while i < 256 {
            bytes[i] = i as u8;
            i += 1;
        }
        bytes
    };
    /// What the encoding has at 128 to 159. The gaps are unused.
    const EXTRA: &str = "€\0‚ƒ„…†‡ˆ‰Š‹Œ\0Ž\0\0‘’“”•–—˜™š›œ\0žŸ";
    let one = |index: usize| Some(&BYTES[index..=index]);
    match c {
        ' '..='~' | '\u{a0}'..='ÿ' => one(c as usize),
        // Zero width: joiners, marks of direction, and combining accents.
        '\u{200b}'..='\u{200f}' | '\u{feff}' | '\u{300}'..='\u{36f}' => Some(b""),
        c if c.is_whitespace() => Some(b" "),
        '−' | '‐' | '‑' => Some(b"-"),
        '→' => Some(b"->"),
        '≤' => Some(b"<="),
        '≥' => Some(b">="),
        'ł' => Some(b"l"),
        'Ł' => Some(b"L"),
        'đ' => Some(b"d"),
        'Đ' => one(0xd0),
        'ı' => Some(b"i"),
        '\0'..='\x1f' | '\x7f' => Some(b""),
        c => match EXTRA.chars().position(|extra| extra == c) {
            Some(index) => one(128 + index),
            None => {
                let base = std::iter::once(c).nfd().next()?;
                base.is_ascii_alphanumeric()
                    .then(|| one(base as usize))
                    .flatten()
            }
        },
    }
}

/// The finished file.
pub fn write(title: &str, pages: Vec<Page>) -> Vec<u8> {
    let mut pdf = Pdf::new();
    let [catalog, tree, info, regular, bold] = std::array::from_fn(|i| Ref::new(i as i32 + 1));
    let page_ref = |i: usize| Ref::new(6 + 2 * i as i32);
    pdf.catalog(catalog).pages(tree);
    pdf.document_info(info)
        .title(TextStr(title))
        .creator(TextStr("Adventure Sheet"));
    pdf.pages(tree)
        .kids((0..pages.len()).map(page_ref))
        .count(pages.len() as i32);
    for (id, name) in [(regular, "Helvetica"), (bold, "Helvetica-Bold")] {
        pdf.type1_font(id)
            .base_font(Name(name.as_bytes()))
            .encoding_predefined(Name(b"WinAnsiEncoding"));
    }
    for (i, drawn) in pages.into_iter().enumerate() {
        let content = Ref::new(page_ref(i).get() + 1);
        let mut page = pdf.page(page_ref(i));
        page.media_box(Rect::new(0.0, 0.0, WIDTH, HEIGHT));
        page.parent(tree);
        page.contents(content);
        page.resources()
            .fonts()
            .pair(Name(b"F1"), regular)
            .pair(Name(b"F2"), bold);
        page.finish();
        pdf.stream(content, &compress(&drawn.content.finish()))
            .filter(Filter::FlateDecode);
    }
    pdf.finish()
}

fn compress(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder
        .write_all(bytes)
        .and_then(|()| encoder.finish())
        .expect("writing to memory does not fail")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_without_a_place_lose_their_accent() {
        assert_eq!(encode("Zoë – “hi”"), b"Zo\xeb \x96 \x93hi\x94");
        assert_eq!(encode("Tōru Łucja"), b"Toru Lucja");
        assert_eq!(encode("a\u{301}\tb"), b"a b");
        assert_eq!(encode("曹操"), b"??");
        assert!(loses_letters("曹操") && !loses_letters("Tōru • 1½"));
    }

    #[test]
    fn lines_break_at_spaces_and_inside_long_words() {
        let wrap = |text, width| wrap(text, Font::Regular, 10.0, width);
        assert_eq!(wrap("one two three", 40.0), ["one two", "three"]);
        assert_eq!(wrap("", 40.0), [""; 0]);
        let pieces = wrap("go Abcdefghijklmnop", 30.0);
        assert_eq!(pieces.concat(), "goAbcdefghijklmnop");
        assert!(
            pieces
                .iter()
                .all(|p| text_width(p, Font::Regular, 10.0) <= 30.0)
        );
        // Not even one letter fits.
        assert_eq!(wrap("ab", 1.0), ["a", "b"]);
    }

    #[test]
    fn text_shrinks_before_it_is_cut() {
        let style = Style::new(10.0);
        assert_eq!(fit("Biru", style, 100.0), (10.0, "Biru".into()));
        let (size, text) = fit("Biru the Wise", style, 45.0);
        assert!(size < 10.0 && text == "Biru the Wise", "{size} {text}");
        let (size, text) = fit(&"long ".repeat(20), style, 45.0);
        assert!(size == 5.0 && text.ends_with('…'), "{size} {text}");
    }
}
