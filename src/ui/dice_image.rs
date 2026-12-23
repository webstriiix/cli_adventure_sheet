//! Images in the terminal with the kitty graphics protocol, and the numbers
//! written on them.
//!
//! https://sw.kovidgoyal.net/kitty/graphics-protocol/ The control codes follow
//! tinhorn (https://github.com/puradox/tinhorn), MIT or Apache-2.0.

use std::f32::consts::{PI, TAU};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use base64::{Engine, prelude::BASE64_STANDARD};
use crossterm::{QueueableCommand, cursor};
use flate2::{Compression, write::ZlibEncoder};
use glam::{Vec2, Vec3};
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

// ── Numbers ──────────────────────────────────────────────────────────────────

/// Width of a digit when it is 1 high.
const WIDTH: f32 = 0.56;
/// Space between two digits.
const GAP: f32 = 0.24;
/// Half the width of a stroke, and of its dark outline.
const STROKE: f32 = 0.085;
const OUTLINE: f32 = 0.16;

/// Part of an ellipse as points. Angles go clockwise from the right.
fn arc(center: (f32, f32), radius: (f32, f32), from: f32, to: f32) -> Vec<Vec2> {
    (0..=20)
        .map(|i| {
            let angle = from + (to - from) * i as f32 / 20.0;
            let (sin, cos) = angle.sin_cos();
            Vec2::new(center.0 + radius.0 * cos, center.1 + radius.1 * sin)
        })
        .collect()
}

fn line(points: &[(f32, f32)]) -> Vec<Vec2> {
    points.iter().map(|&(x, y)| Vec2::new(x, y)).collect()
}

/// The strokes of a digit, in a box `WIDTH` wide and 1 high.
fn strokes(digit: u32) -> Vec<Vec<Vec2>> {
    let turned = |strokes: Vec<Vec<Vec2>>| {
        let flip = |p: Vec2| Vec2::new(WIDTH, 1.0) - p;
        strokes
            .into_iter()
            .map(|s| s.into_iter().map(flip).collect())
            .collect()
    };
    match digit {
        0 => vec![arc((0.28, 0.5), (0.28, 0.5), 0.0, TAU)],
        1 => vec![line(&[(0.08, 0.2), (0.34, 0.0), (0.34, 1.0)])],
        2 => {
            let mut top = arc((0.28, 0.28), (0.28, 0.28), PI, TAU + 0.6);
            top.extend(line(&[(0.0, 1.0), (0.56, 1.0)]));
            vec![top]
        }
        3 => vec![
            arc((0.26, 0.25), (0.26, 0.25), 1.1 * PI, TAU + PI / 2.0),
            arc((0.26, 0.74), (0.30, 0.26), -PI / 2.0, 0.9 * PI),
        ],
        4 => vec![line(&[(0.42, 1.0), (0.42, 0.0), (0.0, 0.7), (0.56, 0.7)])],
        5 => {
            let mut bowl = line(&[(0.5, 0.0), (0.08, 0.0), (0.04, 0.44)]);
            bowl.extend(arc((0.25, 0.68), (0.31, 0.32), -0.72 * PI, 0.8 * PI));
            vec![bowl]
        }
        6 => vec![
            arc((0.28, 0.69), (0.28, 0.31), 0.0, TAU),
            arc((0.50, 0.69), (0.50, 0.69), PI, 1.48 * PI),
        ],
        7 => vec![line(&[(0.0, 0.0), (0.56, 0.0), (0.18, 1.0)])],
        8 => vec![
            arc((0.28, 0.24), (0.24, 0.24), 0.0, TAU),
            arc((0.28, 0.74), (0.28, 0.26), 0.0, TAU),
        ],
        _ => turned(strokes(6)),
    }
}

fn distance_to(point: Vec2, strokes: &[Vec<Vec2>]) -> f32 {
    strokes
        .iter()
        .flat_map(|s| s.windows(2))
        .map(|ends| {
            let along = ends[1] - ends[0];
            let t = (point - ends[0]).dot(along) / along.length_squared().max(1e-9);
            point.distance(ends[0] + along * t.clamp(0.0, 1.0))
        })
        .fold(f32::MAX, f32::min)
}

/// Write a number on a die at `center` that is `radius` pixels large.
pub fn write_number(
    rgb: &mut [u8],
    width: usize,
    center: Vec2,
    radius: f32,
    number: u32,
    ink: Vec3,
) {
    let digits: Vec<u32> = number
        .to_string()
        .chars()
        .filter_map(|c| c.to_digit(10))
        .collect();
    let units = digits.len() as f32 * (WIDTH + GAP) - GAP;
    let size = (radius * 0.75).min(radius * 1.15 / units);
    let height = rgb.len() / 3 / width;
    let mut corner = center - Vec2::new(units, 1.0) * size / 2.0;
    // Dark on a light number, light on a dark one.
    let outline = if ink.element_sum() < 0.6 {
        Vec3::splat(0.95)
    } else {
        Vec3::splat(0.04)
    };
    for digit in digits {
        let strokes = strokes(digit);
        let low = (corner - Vec2::splat(OUTLINE * size + 1.0)).max(Vec2::ZERO);
        let high = corner + Vec2::new(WIDTH + OUTLINE, 1.0 + OUTLINE) * size + 1.0;
        for y in low.y as usize..(high.y.max(0.0) as usize).min(height) {
            for x in low.x as usize..(high.x.max(0.0) as usize).min(width) {
                let point = (Vec2::new(x as f32, y as f32) + 0.5 - corner) / size;
                let distance = distance_to(point, &strokes);
                // How much of the pixel is inside, for smooth edges.
                let cover = |edge: f32| ((edge - distance) * size + 0.5).clamp(0.0, 1.0);
                if cover(OUTLINE) == 0.0 {
                    continue;
                }
                let pixel = &mut rgb[(y * width + x) * 3..][..3];
                let old = Vec3::from_array([0, 1, 2].map(|c| f32::from(pixel[c]) / 255.0));
                let color = old
                    .lerp(outline, cover(OUTLINE) * 0.85)
                    .lerp(ink, cover(STROKE));
                for (c, value) in color.to_array().into_iter().enumerate() {
                    pixel[c] = (value.clamp(0.0, 1.0) * 255.0) as u8;
                }
            }
        }
        corner.x += (WIDTH + GAP) * size;
    }
}
