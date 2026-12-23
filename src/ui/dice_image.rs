//! Images in the terminal with the kitty graphics protocol.
//!
//! https://sw.kovidgoyal.net/kitty/graphics-protocol/ The control codes follow
//! tinhorn (https://github.com/puradox/tinhorn), MIT or Apache-2.0.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use base64::{Engine, prelude::BASE64_STANDARD};
use crossterm::{QueueableCommand, cursor};
use flate2::{Compression, write::ZlibEncoder};
use ratatui::layout::Rect;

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

/// A file that hands images to a terminal on the same computer, in the user's
/// own directory in memory.
pub fn shared_file(var: impl Fn(&str) -> String) -> Option<PathBuf> {
    let remote = ["SSH_CONNECTION", "SSH_TTY"]
        .iter()
        .any(|name| !var(name).is_empty());
    let dir = var("XDG_RUNTIME_DIR");
    if remote || !Path::new(&dir).is_absolute() {
        return None;
    }
    let name = format!("cli-adventure-sheet-dice-{}.rgb", std::process::id());
    Some(Path::new(&dir).join(name))
}

/// Pixels per cell width that fit the terminal's font.
pub fn scale(cols: u32) -> u32 {
    let cell = crossterm::terminal::window_size()
        .ok()
        .filter(|size| size.rows > 0 && size.height > 0)
        .map_or(16, |size| u32::from(size.height / size.rows));
    (cell / 2).clamp(4, 16).min(MAX_WIDTH / cols.max(1)).max(1)
}

/// Show an image over `area`, in place of the last one. It lies below the text.
pub fn show(
    out: &mut impl Write,
    rgb: &[u8],
    size: (u32, u32),
    area: Rect,
    file: Option<&Path>,
) -> io::Result<()> {
    let mut control = format!(
        "a=T,f=24,i={ID},p=1,z=-1073741825,C=1,q=2,s={},v={},c={},r={}",
        size.0, size.1, area.width, area.height
    );
    let data = match file {
        Some(file) if write_whole(file, rgb).is_ok() => {
            control += ",t=f";
            file.to_string_lossy().into_owned().into_bytes()
        }
        _ => {
            control += ",o=z";
            let mut zlib = ZlibEncoder::new(Vec::new(), Compression::fast());
            zlib.write_all(rgb)?;
            zlib.finish()?
        }
    };
    out.queue(cursor::SavePosition)?;
    out.queue(cursor::MoveTo(area.x, area.y))?;
    let text = BASE64_STANDARD.encode(data);
    let mut chunks = text.as_bytes().chunks(CHUNK).peekable();
    while let Some(chunk) = chunks.next() {
        let more = u8::from(chunks.peek().is_some());
        write!(out, "\x1b_G{control}{}m={more};", separator(&control))?;
        out.write_all(chunk)?;
        out.write_all(b"\x1b\\")?;
        control.clear();
    }
    out.queue(cursor::RestorePosition)?;
    out.flush()
}

fn separator(control: &str) -> &'static str {
    if control.is_empty() { "" } else { "," }
}

/// Replace the file in one step, because the terminal can be reading it.
fn write_whole(file: &Path, data: &[u8]) -> io::Result<()> {
    let new = file.with_extension("new");
    std::fs::write(&new, data)?;
    std::fs::rename(&new, file)
}

/// Take the image off the screen.
pub fn remove(out: &mut impl Write) -> io::Result<()> {
    write!(out, "\x1b_Ga=d,d=I,i={ID},q=2;\x1b\\")?;
    out.flush()
}
