//! Images in the terminal with the kitty graphics protocol.
//!
//! https://sw.kovidgoyal.net/kitty/graphics-protocol/ The control codes follow
//! tinhorn (https://github.com/puradox/tinhorn), MIT or Apache-2.0.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use base64::{Engine, prelude::BASE64_STANDARD};
use crossterm::{QueueableCommand, cursor};
use flate2::{Compression, write::ZlibEncoder};
use ratatui::layout::{Rect, Size};

use crate::dice_scene::Piece;

/// Wider images take too long to send for every frame.
const MAX_WIDTH: u32 = 1600;
/// The protocol's limit for one escape code.
const CHUNK: usize = 4096;
/// Our image, so that no other program's image is touched.
const ID: u32 = 7320;

/// Whether the terminal shows images, going by its environment. Inside tmux and
/// screen the image codes do not arrive.
pub fn supported(var: impl Fn(&str) -> String) -> bool {
    let term = var("TERM").to_lowercase();
    if !var("TMUX").is_empty() || term.starts_with("tmux") || term.starts_with("screen") {
        return false;
    }
    let program = var("TERM_PROGRAM").to_lowercase();
    term.contains("kitty")
        || term.contains("ghostty")
        || !var("KITTY_WINDOW_ID").is_empty()
        || program == "ghostty"
        || program == "wezterm"
}

/// Files that hand images to a terminal on the same computer, in the user's own
/// directory in memory. kitty refuses a file that is replaced while it opens it,
/// so each image goes to the next one.
#[derive(Debug)]
pub struct SharedFiles {
    paths: [PathBuf; 4],
    next: usize,
}

impl SharedFiles {
    /// `None` when the terminal can be on another computer.
    pub fn new(var: impl Fn(&str) -> String) -> Option<Self> {
        let remote = ["SSH_CONNECTION", "SSH_TTY"]
            .iter()
            .any(|name| !var(name).is_empty());
        let dir = PathBuf::from(var("XDG_RUNTIME_DIR"));
        if remote || !dir.is_absolute() {
            return None;
        }
        let id = std::process::id();
        let paths =
            [0, 1, 2, 3].map(|i| dir.join(format!("cli-adventure-sheet-dice-{id}-{i}.rgb")));
        Some(Self { paths, next: 0 })
    }

    fn write(&mut self, data: &[u8]) -> io::Result<&Path> {
        let path = &self.paths[self.next];
        self.next = (self.next + 1) % self.paths.len();
        // Replaced in one step, in case the terminal is that far behind.
        let new = path.with_extension("new");
        std::fs::write(&new, data)?;
        std::fs::rename(&new, path)?;
        Ok(path)
    }

    pub fn remove(&self) {
        for path in &self.paths {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Pixels per cell width that fit the terminal's font.
pub fn scale(cols: u32) -> u32 {
    let cell = crossterm::terminal::window_size()
        .ok()
        .filter(|size| size.rows > 0 && size.height > 0)
        .map_or(16, |size| u32::from(size.height / size.rows));
    (cell / 2).clamp(4, 16).min(MAX_WIDTH / cols.max(1)).max(1)
}

/// Show pieces of a transparent image on top of the text, in place of the last
/// image. `cells` is the size of the screen and `cell` that of a cell in pixels.
pub fn show_pieces(
    out: &mut impl Write,
    rgba: &[u8],
    size: (u32, u32),
    pieces: &[Piece],
    (cells, cell): (Size, (u32, u32)),
    files: Option<&mut SharedFiles>,
) -> io::Result<()> {
    // The terminal shows it all at once, not dice by dice.
    out.write_all(b"\x1b[?2026h")?;
    out.queue(cursor::SavePosition)?;
    let control = format!("a=t,f=32,i={ID},q=2,s={},v={}", size.0, size.1);
    send(out, control, rgba, files)?;
    let screen = (
        u32::from(cells.width) * cell.0,
        u32::from(cells.height) * cell.1,
    );
    for (i, piece) in pieces.iter().enumerate() {
        // What sticks out on the left or top is cut off, else it would move.
        let cut = |to: i32| to.min(0).unsigned_abs();
        let (left, top) = (cut(piece.to.0), cut(piece.to.1));
        let at = |to: i32| to.max(0).unsigned_abs();
        let (x, y) = (at(piece.to.0), at(piece.to.1));
        let width = piece
            .size
            .saturating_sub(left)
            .min(screen.0.saturating_sub(x));
        let height = piece
            .size
            .saturating_sub(top)
            .min(screen.1.saturating_sub(y));
        if width == 0 || height == 0 {
            continue;
        }
        out.queue(cursor::MoveTo((x / cell.0) as u16, (y / cell.1) as u16))?;
        write!(
            out,
            "\x1b_Ga=p,i={ID},p={},q=2,C=1,z={},x={},y={},w={width},h={height},X={},Y={};\x1b\\",
            i + 1,
            piece.layer.max(1),
            piece.from.0 + left,
            piece.from.1 + top,
            x % cell.0,
            y % cell.1,
        )?;
    }
    out.queue(cursor::RestorePosition)?;
    out.write_all(b"\x1b[?2026l")?;
    out.flush()
}

/// Show an image over `area`, in place of the last one. It lies below the text.
pub fn show(
    out: &mut impl Write,
    rgb: &[u8],
    size: (u32, u32),
    area: Rect,
    files: Option<&mut SharedFiles>,
) -> io::Result<()> {
    let control = format!(
        "a=T,f=24,i={ID},p=1,z=-1073741825,C=1,q=2,s={},v={},c={},r={}",
        size.0, size.1, area.width, area.height
    );
    out.queue(cursor::SavePosition)?;
    out.queue(cursor::MoveTo(area.x, area.y))?;
    send(out, control, rgb, files)?;
    out.queue(cursor::RestorePosition)?;
    out.flush()
}

fn send(
    out: &mut impl Write,
    mut control: String,
    pixels: &[u8],
    files: Option<&mut SharedFiles>,
) -> io::Result<()> {
    let data = match files.map(|files| files.write(pixels)) {
        Some(Ok(file)) => {
            control += ",t=f";
            file.to_string_lossy().into_owned().into_bytes()
        }
        _ => {
            control += ",o=z";
            let mut zlib = ZlibEncoder::new(Vec::new(), Compression::fast());
            zlib.write_all(pixels)?;
            zlib.finish()?
        }
    };
    let text = BASE64_STANDARD.encode(data);
    let mut chunks = text.as_bytes().chunks(CHUNK).peekable();
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        write!(out, "\x1b_G{control}{}m={more};", separator(&control))?;
        out.write_all(chunk)?;
        out.write_all(b"\x1b\\")?;
        control.clear();
    }
    Ok(())
}

fn separator(control: &str) -> &'static str {
    if control.is_empty() { "" } else { "," }
}

/// Take the image off the screen.
pub fn remove(out: &mut impl Write) -> io::Result<()> {
    write!(out, "\x1b_Ga=d,d=I,i={ID},q=2;\x1b\\")?;
    out.flush()
}
