//! Animations over the finished screen.
//!
//! The screens know nothing of them. After each frame [`Fx::draw`] compares the
//! app with the frame before, starts what fits the change, and moves or paints
//! over cells of the finished picture. Without a running animation nothing is
//! drawn again, so the app stays idle.

use std::time::Duration;

use crossterm::event::KeyCode;
use ratatui::{
    buffer::{Buffer, Cell},
    layout::Rect,
    style::{Color, Modifier, Style},
};
use uuid::Uuid;

use crate::app::ui_state::{Screen, SheetTab};
use crate::app::{App, Click, Mouse};
use crate::utils::storage::{self, Look};

mod pixels;

use pixels::{LETTER_HEIGHT, LETTER_STEP, Pixels};

/// Background of the selected row while the cursor arrives.
pub const SELECTED: Color = Color::Rgb(50, 50, 80);

const FRAME: Duration = Duration::from_millis(16);
/// Between two beats of the HP bar of someone about to fall.
const BEAT: Duration = Duration::from_millis(400);
/// Time that passes at most between two frames, so that an animation is still
/// seen from its start after a request to the server.
const MAX_TICK: f32 = 0.05;

/// Seconds that a row is late compared to the one above it.
const ROW_DELAY: f32 = 0.006;
const LIDS_CLOSE: f32 = 0.5;
const LIDS_OPEN: f32 = 2.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// The rows of an area slide in, from the right when going forward.
    Slide {
        area: Rect,
        forward: bool,
    },
    /// A popup opens from its middle line.
    Unfold(Rect),
    /// The cursor goes from one row to another.
    Cursor {
        from: Rect,
        to: Rect,
    },
    /// Damage, with the filled part of the HP bar before and after.
    Hit {
        amount: i32,
        bar: (f32, f32),
    },
    Heal {
        amount: i32,
        bar: (f32, f32),
    },
    Sparks {
        from: Rect,
        color: Color,
    },
    Embers,
    Critical,
    Fumble,
    LongRest,
}

impl Kind {
    fn seconds(self) -> f32 {
        match self {
            Kind::Slide { area, .. } => 0.24 + ROW_DELAY * f32::from(area.height),
            Kind::Unfold(_) => 0.16,
            Kind::Cursor { .. } => 0.3,
            Kind::Hit { .. } => 1.0,
            Kind::Heal { .. } => 1.1,
            Kind::Sparks { .. } => 0.6,
            Kind::Embers => 1.2,
            Kind::Critical => 1.6,
            Kind::Fumble => 1.7,
            Kind::LongRest => LIDS_OPEN + 0.5,
        }
    }

    /// These hide much of the screen, so a key press ends them.
    fn covers_the_screen(self) -> bool {
        matches!(self, Kind::Critical | Kind::Fumble | Kind::LongRest)
    }
}

#[derive(Debug, Clone, Copy)]
struct Playing {
    kind: Kind,
    age: f32,
}

/// What an animation can come from.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    screen: Screen,
    character: Option<Uuid>,
    tab: usize,
    sub_tab: usize,
    /// Current, maximum and temporary.
    hp: (i32, i32, i32),
    slots: [u8; 9],
    pact_spent: i32,
    inspiration: bool,
    /// The d20 of a finished roll.
    natural: Option<u32>,
    /// The numbers can still change to what the server knows.
    refreshing: bool,
}

impl Snapshot {
    pub fn of(app: &App) -> Self {
        let character = app.active_character.as_ref();
        Self {
            screen: app.screen,
            character: character.map(|c| c.id),
            tab: app.sheet_tab_index,
            sub_tab: match app.sheet_tab {
                SheetTab::Actions => app.actions_sub_tab as usize,
                SheetTab::Spells => app.spell_level_tab_index,
                SheetTab::Features => app.features_sub_tab as usize,
                _ => 0,
            },
            hp: character.map_or((0, 0, 0), |c| (c.current_hp, c.max_hp, c.temp_hp)),
            slots: app.spell_slots_used,
            pact_spent: app.pact_magic().map_or(0, |pact| pact.expended),
            inspiration: character.is_some_and(|c| c.inspiration),
            natural: app
                .dice
                .as_ref()
                .filter(|dice| dice.finished)
                .and_then(|dice| dice.natural()),
            refreshing: app.refreshing(),
        }
    }

    fn hp_part(&self) -> f32 {
        (self.hp.0 as f32 / self.hp.1.max(1) as f32).clamp(0.0, 1.0)
    }

    fn badly_hurt(&self) -> bool {
        self.screen == Screen::CharacterSheet && self.hp.1 > 0 && self.hp.0 <= self.hp.1 / 4
    }
}

/// Without [`Fx::from_settings`] nothing moves, which tests rely on.
#[derive(Default)]
pub struct Fx {
    ready: bool,
    look: Look,
    playing: Vec<Playing>,
    /// Seconds for what repeats.
    clock: f32,
    before: Option<Snapshot>,
    cursor_before: Option<Rect>,
    popup_before: Option<Rect>,
    /// The HP bar beats on the screen.
    beating: bool,
}

impl Fx {
    pub fn from_settings() -> Self {
        Self {
            ready: true,
            look: storage::load_look(),
            ..Self::default()
        }
    }

    fn still(&self) -> bool {
        !self.ready || self.look.calm
    }

    /// Switch the animations off or on. Returns a line for the player.
    pub fn switch(&mut self) -> String {
        self.look.calm = !self.look.calm;
        let state = if self.look.calm { "off" } else { "on" };
        if self.ready
            && let Err(e) = storage::save_look(&self.look)
        {
            return format!("Animations {state}, but not saved: {e}");
        }
        format!("Animations {state} (m to switch)")
    }

    /// How long the screen stays right without drawing it again, if not forever.
    pub fn wait(&self) -> Option<Duration> {
        if !self.playing.is_empty() {
            Some(FRAME)
        } else {
            self.beating.then_some(BEAT)
        }
    }

    pub fn tick(&mut self, seconds: f32) {
        self.clock += seconds;
        for playing in &mut self.playing {
            playing.age += seconds.min(MAX_TICK);
        }
        self.playing.retain(|p| p.age < p.kind.seconds());
    }

    /// End what hides the screen.
    pub fn skip(&mut self) {
        self.playing.retain(|p| !p.kind.covers_the_screen());
    }

    pub fn long_rest(&mut self) {
        self.start(Kind::LongRest);
    }

    pub fn short_rest(&mut self) {
        self.start(Kind::Embers);
    }

    fn start(&mut self, kind: Kind) {
        if !self.still() {
            // The newest one of a kind replaces the others.
            let same = std::mem::discriminant(&kind);
            self.playing
                .retain(|p| std::mem::discriminant(&p.kind) != same);
            self.playing.push(Playing { kind, age: 0.0 });
        }
    }

    /// Animate the finished screen in `buf`.
    pub fn draw(&mut self, now: Snapshot, mouse: &Mouse, buf: &mut Buffer) {
        if self.still() {
            self.playing.clear();
            self.beating = false;
            self.before = None;
            return;
        }
        self.notice(&now, mouse, buf.area);
        self.beating = now.badly_hurt() && mouse.hp_bar.get().is_some();
        if self.beating
            && (self.clock / BEAT.as_secs_f32()) as i32 % 2 == 1
            && let Some(bar) = mouse.hp_bar.get()
        {
            hp_bar(buf, bar, now.hp_part(), Color::LightRed);
        }

        let mut playing = std::mem::take(&mut self.playing);
        // What hides the screen comes last.
        playing.sort_by_key(|p| p.kind.covers_the_screen());
        let mut pixels = Pixels::new(buf.area);
        for Playing { kind, age } in &playing {
            draw(*kind, *age, mouse, &mut pixels, buf);
        }
        pixels.draw(buf);
        for Playing { kind, age } in &playing {
            match kind {
                Kind::Hit { .. } => shake(buf, *age),
                Kind::Fumble => shake(buf, *age - 0.1),
                _ => {}
            }
        }
        self.playing = playing;
        self.before = Some(now);
    }

    /// Start what fits the difference to the last frame.
    fn notice(&mut self, now: &Snapshot, mouse: &Mouse, screen: Rect) {
        let cursor = mouse.cursor.get();
        let cursor_before = std::mem::replace(&mut self.cursor_before, cursor);
        let popup = mouse.popup.get();
        let popup_before = std::mem::replace(&mut self.popup_before, popup);
        let Some(before) = self.before.take() else {
            return;
        };

        if (before.screen, before.character) != (now.screen, now.character) {
            self.playing.retain(|p| p.kind.covers_the_screen());
            self.start(Kind::Slide {
                area: screen,
                forward: !matches!(now.screen, Screen::CharacterList | Screen::Login),
            });
            return;
        }
        if before.tab != now.tab {
            self.start(Kind::Slide {
                area: mouse.content.get(),
                forward: now.tab > before.tab,
            });
        } else if before.sub_tab != now.sub_tab {
            self.start(Kind::Slide {
                area: mouse.page.get(),
                forward: now.sub_tab > before.sub_tab,
            });
        }
        if let Some(popup) = popup
            && popup_before != Some(popup)
        {
            self.start(Kind::Unfold(popup));
        }
        if let (Some(from), Some(to)) = (cursor_before, cursor)
            && from.y != to.y
            && (from.x, from.width) == (to.x, to.width)
            && (before.tab == now.tab || to.x < mouse.content.get().x)
        {
            self.start(Kind::Cursor { from, to });
        }

        if let Some(natural) = now.natural
            && before.natural.is_none()
        {
            match natural {
                20 => self.start(Kind::Critical),
                1 => self.start(Kind::Fumble),
                _ => {}
            }
        }

        // The latest numbers of the server are no event in the game.
        let resting = self.playing.iter().any(|p| p.kind == Kind::LongRest);
        if before.refreshing || resting || now.screen != Screen::CharacterSheet {
            return;
        }
        let bar = (before.hp_part(), now.hp_part());
        let lost = before.hp.0 + before.hp.2 - now.hp.0 - now.hp.2;
        if now.hp.0 > before.hp.0 {
            let amount = now.hp.0 - before.hp.0;
            self.start(Kind::Heal { amount, bar });
        } else if lost > 0 && before.hp.1 == now.hp.1 {
            self.start(Kind::Hit { amount: lost, bar });
        }
        let pact =
            (before.pact_spent != now.pact_spent).then_some(now.pact_spent > before.pact_spent);
        let level = (0..9).find(|&i| before.slots[i] != now.slots[i]);
        let spent = level.map(|i| now.slots[i] > before.slots[i]).or(pact);
        if let Some(spent) = spent
            && let Some(from) = mouse.area_of(|click| match (click, level) {
                (Click::Slots(i), Some(level)) => i == level,
                (Click::Slots(_), None) => true,
                _ => false,
            })
        {
            let color = if spent { Color::Cyan } else { Color::Green };
            self.start(Kind::Sparks { from, color });
        }
        if now.inspiration
            && !before.inspiration
            && let Some(from) = mouse.area_of(|click| click == Click::Key(KeyCode::Char('i')))
        {
            let color = Color::Yellow;
            self.start(Kind::Sparks { from, color });
        }
    }
}

// ── Drawing ──────────────────────────────────────────────────────────────────

/// A bar of heavy line, `part` of it filled.
pub fn hp_bar(buf: &mut Buffer, area: Rect, part: f32, color: Color) {
    let halves = (part * f32::from(area.width) * 2.0).round() as u16;
    // Someone who still stands has something in the bar.
    let halves = halves.max(u16::from(part > 0.0));
    for (i, x) in (area.left()..area.right()).enumerate() {
        let (symbol, color) = match halves.saturating_sub(2 * i as u16) {
            0 => ("─", Color::DarkGray),
            1 => ("╸", color),
            _ => ("━", color),
        };
        buf[(x, area.y)].set_symbol(symbol).set_fg(color);
    }
}

fn draw(kind: Kind, age: f32, mouse: &Mouse, pixels: &mut Pixels, buf: &mut Buffer) {
    let part = age / kind.seconds();
    match kind {
        Kind::Slide { area, forward } => slide(buf, area, forward, age),
        Kind::Unfold(popup) => {
            if let Some(base) = &*mouse.under_popup.borrow() {
                unfold(buf, base, popup, ease(part));
            }
        }
        Kind::Cursor { from, to } => cursor(buf, from, to, age),
        Kind::Hit { amount, bar } => {
            hit(mouse, pixels, buf, amount, age);
            if let Some(area) = mouse.hp_bar.get() {
                let left = bar.0 + (bar.1 - bar.0) * ease((age - 0.25) / 0.6);
                lost(buf, area, bar.1, left);
            }
        }
        Kind::Heal { amount, bar } => {
            heal(mouse, pixels, buf, amount, age);
            if let Some(area) = mouse.hp_bar.get() {
                let now = bar.0 + (bar.1 - bar.0) * ease(age / 0.8);
                hp_bar(buf, area, now, Color::LightGreen);
            }
        }
        Kind::Sparks { from, color } => sparks(pixels, from, color, age, part),
        Kind::Embers => embers(pixels, mouse.content.get(), age, part),
        Kind::Critical => critical(pixels, buf, age, kind.seconds()),
        Kind::Fumble => fumble(pixels, buf, age, kind.seconds()),
        Kind::LongRest => long_rest(pixels, buf, age),
    }
}

/// From 0 to 1, fast at first.
fn ease(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

/// Like [`ease`], but a little too far on the way.
fn spring(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0) - 1.0;
    1.0 + 2.7 * t.powi(3) + 1.7 * t.powi(2)
}

/// A number from 0 to 1 that is always the same for the same `i` and `salt`.
fn noise(i: u32, salt: u32) -> f32 {
    let mut n = i.wrapping_mul(0x9E37_79B9) ^ salt.wrapping_mul(0x85EB_CA6B);
    n = (n ^ (n >> 15)).wrapping_mul(0x2C1B_3C6D);
    n = (n ^ (n >> 12)).wrapping_mul(0x297A_2D39);
    ((n ^ (n >> 15)) & 0xFFFF) as f32 / 65535.0
}

/// Middle of an area in pixels.
fn middle(area: Rect) -> (f32, f32) {
    (
        f32::from(area.x) + f32::from(area.width) / 2.0,
        f32::from(area.y) * 2.0 + f32::from(area.height),
    )
}

/// Move the cells of a row to the right, or to the left for less than 0.
fn shift(buf: &mut Buffer, row: Rect, by: i32) {
    let row = row.intersection(buf.area);
    let cells: Vec<Cell> = row.positions().map(|p| buf[p].clone()).collect();
    for (i, position) in row.positions().enumerate() {
        buf[position] = usize::try_from(i as i32 - by)
            .ok()
            .and_then(|from| cells.get(from).cloned())
            .unwrap_or_default();
    }
}

fn slide(buf: &mut Buffer, area: Rect, forward: bool, age: f32) {
    for (i, row) in area.rows().enumerate() {
        let left = 1.0 - ease((age - ROW_DELAY * i as f32) / 0.24);
        let by = (left * f32::from(area.width) * 0.5).round() as i32;
        if by > 0 {
            shift(buf, row, if forward { by } else { -by });
        }
    }
}

/// Show what is under the popup where it has not opened yet.
fn unfold(buf: &mut Buffer, base: &Buffer, popup: Rect, part: f32) {
    let hidden = ((1.0 - part) * f32::from(popup.height) / 2.0).round() as u16;
    for (i, row) in popup.rows().enumerate() {
        let i = i as u16;
        if i < hidden || i + hidden >= popup.height {
            for position in row.positions() {
                if let (Some(cell), Some(under)) = (buf.cell_mut(position), base.cell(position)) {
                    *cell = under.clone();
                }
            }
        }
    }
}

fn cursor(buf: &mut Buffer, from: Rect, to: Rect, age: f32) {
    const ARRIVE: f32 = 0.14;
    let front = ease(age / ARRIVE);
    let split = |row: Rect| row.x + (f32::from(row.width) * front) as u16;
    // The light leaves the old row to the right and enters the new one from the
    // left.
    if front < 1.0 {
        for x in split(from)..from.right() {
            if let Some(cell) = buf.cell_mut((x, from.y)) {
                cell.set_bg(SELECTED);
            }
        }
    }
    // On most tabs only the text marks the cursor, so there the light goes out.
    let fading = 1.0 - (age - ARRIVE) / 0.16;
    let light = match fading {
        1.0.. => SELECTED,
        0.5.. => Color::Rgb(38, 38, 60),
        _ => Color::Rgb(26, 26, 42),
    };
    for x in to.left()..to.right() {
        let Some(cell) = buf.cell_mut((x, to.y)) else {
            continue;
        };
        if x >= split(to) {
            if cell.bg == SELECTED {
                cell.bg = Color::Reset;
            }
        } else if cell.bg == Color::Reset {
            cell.bg = light;
        }
    }
}

/// Move the whole screen from side to side.
fn shake(buf: &mut Buffer, age: f32) {
    const STEPS: [i32; 7] = [2, -2, 2, -1, 1, -1, 0];
    let by = usize::try_from((age / 0.04).floor() as i32)
        .ok()
        .and_then(|i| STEPS.get(i));
    if let Some(&by) = by
        && by != 0
    {
        for row in buf.area.rows() {
            shift(buf, row, by);
        }
    }
}

/// The part of the HP bar from `now` to `left`, which is about to go.
fn lost(buf: &mut Buffer, area: Rect, now: f32, left: f32) {
    let x = |part: f32| area.x + (part * f32::from(area.width)).round() as u16;
    for x in x(now)..x(left).min(area.right()) {
        buf[(x, area.y)].set_symbol("━").set_fg(Color::LightRed);
    }
}

/// As large as letters can be for `width` by `height` pixels, up to `most`.
fn letter_scale(letters: usize, width: i32, height: i32, most: i32) -> i32 {
    let wide = width / (letters as i32 * LETTER_STEP);
    wide.min(height / LETTER_HEIGHT).clamp(1, most)
}

/// A number over the text around `center`, with room to read it.
fn number(
    pixels: &mut Pixels,
    buf: &mut Buffer,
    text: &str,
    center: (f32, f32),
    scale: i32,
    color: Color,
) {
    let width = (text.len() as i32 * LETTER_STEP - 1) * scale;
    let (x, y) = (
        center.0 as i32 - width / 2,
        center.1 as i32 - LETTER_HEIGHT * scale / 2,
    );
    clear(
        buf,
        x - 2,
        (y - 1).div_euclid(2),
        width + 4,
        (LETTER_HEIGHT * scale) / 2 + 2,
    );
    for (color, off) in [(Color::DarkGray, 1), (color, 0)] {
        for (i, letter) in text.chars().enumerate() {
            let at = (x + i as i32 * LETTER_STEP * scale + off, y + off);
            pixels.letter(letter, at, scale, |_| color);
        }
    }
}

/// Empty the cells of a rectangle that can reach out of the screen.
fn clear(buf: &mut Buffer, x: i32, y: i32, width: i32, height: i32) {
    for y in y..y + height {
        for x in x..x + width {
            if let (Ok(x), Ok(y)) = (u16::try_from(x), u16::try_from(y))
                && let Some(cell) = buf.cell_mut((x, y))
            {
                cell.reset();
            }
        }
    }
}

fn number_scale(area: Rect, letters: usize) -> i32 {
    letter_scale(
        letters,
        i32::from(area.width) / 2,
        i32::from(area.height),
        3,
    )
}

fn hit(mouse: &Mouse, pixels: &mut Pixels, buf: &mut Buffer, amount: i32, age: f32) {
    let area = mouse.content.get();
    let (cx, cy) = middle(area);
    let text = format!("-{amount}");
    let scale = number_scale(area, text.len());

    // A cut from the upper right to the lower left, then the number.
    let (dx, dy) = (f32::from(area.width) * 0.4, f32::from(area.height) * 0.8);
    let (start, end) = ((cx + dx, cy - dy), (cx - dx, cy + dy));
    let along = |t: f32| {
        (
            start.0 + (end.0 - start.0) * t,
            start.1 + (end.1 - start.1) * t,
        )
    };
    let (tail, head) = (ease((age - 0.12) / 0.16), ease(age / 0.12));
    if tail < 1.0 {
        pixels.slash(along(tail), along(head), 5.0, Color::LightRed);
        pixels.slash(along(tail), along(head), 2.0, Color::White);
    }
    if age < 0.08 {
        return;
    }
    let splinters = (8 + amount).min(40) as u32;
    let t = age - 0.08;
    for i in 0..splinters {
        let angle = noise(i, 1) * std::f32::consts::TAU;
        let speed = 30.0 + 70.0 * noise(i, 2);
        let size = (1.0 + 2.0 * noise(i, 3)) * (1.0 - t / 0.9);
        let at = (
            cx + angle.cos() * speed * 1.3 * t,
            cy + angle.sin() * speed * t + 60.0 * t * t,
        );
        let color = if i % 3 == 0 {
            Color::LightRed
        } else {
            Color::Red
        };
        pixels.diamond(at, size, color);
    }
    // Large at first and gone at the end.
    if age < 0.92 {
        let grown = if age < 0.14 { scale + 1 } else { scale };
        let color = if age < 0.14 { Color::White } else { Color::Red };
        number(pixels, buf, &text, (cx, cy), grown, color);
    }
}

fn heal(mouse: &Mouse, pixels: &mut Pixels, buf: &mut Buffer, amount: i32, age: f32) {
    let area = mouse.content.get();
    let (cx, cy) = middle(area);
    let text = format!("+{amount}");
    let scale = number_scale(area, text.len());
    let width = (text.len() as i32 * LETTER_STEP * scale) as f32;
    for i in 0..18 {
        let t = age * (0.7 + 0.6 * noise(i, 4)) - 0.3 * noise(i, 5);
        if (0.0..0.8).contains(&t) {
            let x = cx + (noise(i, 6) - 0.5) * width * 2.2;
            let y = cy + 10.0 - 34.0 * t;
            let color = if i % 3 == 0 {
                Color::LightGreen
            } else {
                Color::Green
            };
            pixels.diamond((x, y), 2.6 * (1.0 - t / 0.8), color);
        }
    }
    if age < 1.0 {
        let y = cy + 8.0 * (1.0 - spring(age / 0.3));
        number(pixels, buf, &text, (cx, y), scale, Color::Green);
    }
}

fn sparks(pixels: &mut Pixels, from: Rect, color: Color, age: f32, part: f32) {
    let (_, cy) = middle(from);
    for i in 0..14 {
        let x = f32::from(from.x) + noise(i, 1) * f32::from(from.width);
        let angle = -std::f32::consts::PI * noise(i, 2);
        let speed = 24.0 + 40.0 * noise(i, 3);
        let at = (
            x + angle.cos() * speed * age,
            cy + angle.sin() * speed * age + 70.0 * age * age,
        );
        let color = if i % 4 == 0 { Color::White } else { color };
        pixels.diamond(at, 1.6 * (1.0 - part), color);
    }
}

/// Sparks of a campfire, for a short rest.
fn embers(pixels: &mut Pixels, area: Rect, age: f32, part: f32) {
    let bottom = f32::from(area.bottom()) * 2.0;
    for i in 0..46 {
        let t = age - 0.4 * noise(i, 1);
        if t < 0.0 {
            continue;
        }
        let speed = f32::from(area.height) * (0.9 + 1.1 * noise(i, 2));
        let sway = (t * 5.0 + 6.0 * noise(i, 3)).sin() * 2.0;
        let x = f32::from(area.x) + noise(i, 4) * f32::from(area.width) + sway;
        let color = [Color::Yellow, Color::LightRed, Color::Red][i as usize % 3];
        pixels.diamond((x, bottom - speed * t), 2.4 * (1.0 - part), color);
    }
}

/// Clear a strip for large letters. Returns their place and scale once the
/// strip is open.
fn strip(buf: &mut Buffer, letters: usize, open: f32, color: Color) -> Option<((i32, i32), i32)> {
    let (width, height) = (i32::from(buf.area.width), i32::from(buf.area.height) * 2);
    let scale = letter_scale(letters, width - 4, height / 3, 3);
    let rows = LETTER_HEIGHT * scale / 2 + 3;
    let center = (i32::from(buf.area.height) / 3).max(rows / 2 + 1);
    let shown = (open * rows as f32).round() as i32;
    if shown < 2 {
        return None;
    }
    let top = center - shown / 2;
    clear(buf, 0, top, width, shown);
    let line = "━".repeat(width as usize);
    for y in [top, top + shown - 1] {
        if (0..i32::from(buf.area.height)).contains(&y) {
            buf.set_string(0, y as u16, &line, Style::new().fg(color));
        }
    }
    let x = (width - (letters as i32 * LETTER_STEP - 1) * scale) / 2;
    (shown == rows).then_some(((x, (center - rows / 2) * 2 + 3), scale))
}

/// How far the strip is open: it opens at first and closes at the end.
fn opened(age: f32, seconds: f32) -> f32 {
    ease(age / 0.15).min(((seconds - age) / 0.12).clamp(0.0, 1.0))
}

fn critical(pixels: &mut Pixels, buf: &mut Buffer, age: f32, seconds: f32) {
    const TEXT: &str = "CRITICAL";
    let Some(((x, y), scale)) = strip(buf, TEXT.len(), opened(age, seconds), Color::Yellow) else {
        return;
    };
    let (cx, cy) = (
        f32::from(buf.area.width) / 2.0,
        y as f32 + 3.5 * scale as f32,
    );
    let t = age - 0.15;
    for i in 0..60 {
        let angle = noise(i, 1) * std::f32::consts::TAU;
        let speed = 40.0 + 90.0 * noise(i, 2);
        let at = (
            cx + angle.cos() * (10.0 + speed * 1.6 * t),
            cy + angle.sin() * speed * t + 25.0 * t * t,
        );
        let color = [Color::Yellow, Color::LightYellow, Color::White][i as usize % 3];
        pixels.diamond(at, 3.2 * (1.0 - t / 1.2), color);
    }
    // The letters land one by one, then a light runs over them.
    let light = (t - 0.45) * 130.0 * scale as f32;
    for (i, letter) in TEXT.chars().enumerate() {
        let landed = spring((t - 0.03 * i as f32) / 0.22);
        if landed <= 0.0 {
            continue;
        }
        let from = i as i32 * LETTER_STEP * scale;
        let up = ((1.0 - landed) * 10.0) as i32;
        pixels.letter(letter, (x + from, y - up), scale, |dx| {
            let distance = (from + dx) as f32 - light;
            if distance.abs() < 4.0 * scale as f32 {
                Color::White
            } else {
                Color::Yellow
            }
        });
    }
}

fn fumble(pixels: &mut Pixels, buf: &mut Buffer, age: f32, seconds: f32) {
    const TEXT: &str = "FUMBLE";
    for cell in &mut buf.content {
        cell.modifier.insert(Modifier::DIM);
    }
    let Some(((x, y), scale)) = strip(buf, TEXT.len(), opened(age, seconds), Color::Red) else {
        return;
    };
    // The letters hang for a moment, then drop one by one.
    for (i, letter) in TEXT.chars().enumerate() {
        let t = (age - 0.85 - 0.25 * noise(i as u32, 7)).max(0.0);
        let down = (110.0 * t * t) as i32;
        let aside = ((noise(i as u32, 8) - 0.5) * 16.0 * t) as i32;
        let at = (x + i as i32 * LETTER_STEP * scale + aside, y + down);
        pixels.letter(letter, at, scale, |_| Color::Red);
    }
}

/// The eyes close, the moon rises, and the eyes open again.
fn long_rest(pixels: &mut Pixels, buf: &mut Buffer, age: f32) {
    let area = buf.area;
    let closed = ease(age / LIDS_CLOSE) - ease((age - LIDS_OPEN) / 0.5);
    let half = f32::from(area.height) / 2.0;
    for position in area.positions() {
        let across = f32::from(position.x - area.x) / f32::from(area.width.max(2) - 1) * 2.0 - 1.0;
        let gap = half * (1.0 - closed) * (1.7 - 0.7 * across * across);
        let off = (f32::from(position.y - area.y) + 0.5 - half).abs();
        if off > gap {
            let cell = &mut buf[position];
            cell.reset();
            if off < gap + 1.0 && closed < 0.99 {
                cell.set_symbol("━").set_fg(Color::Blue);
            }
        }
    }
    if closed < 0.99 {
        return;
    }

    let t = age - LIDS_CLOSE;
    for i in 0..(u32::from(area.width) * u32::from(area.height) / 60) {
        let x = (noise(i, 1) * f32::from(area.width)) as u16;
        let y = (noise(i, 2) * f32::from(area.height)) as u16;
        let bright = (t * 4.0 + 6.0 * noise(i, 3)).sin();
        let (symbol, color) = match bright {
            0.6.. => ("✦", Color::White),
            -0.3.. => ("·", Color::Gray),
            _ => ("·", Color::DarkGray),
        };
        if let Some(cell) = buf.cell_mut((area.x + x, area.y + y)) {
            cell.set_symbol(symbol).set_fg(color);
        }
    }
    let (cx, cy) = middle(area);
    let radius = (f32::from(area.height) * 0.4).clamp(5.0, 14.0);
    let cy = cy - radius * 0.5 + 14.0 * (1.0 - ease(t / 0.7));
    let reach = radius as i32 + 1;
    for dy in -reach..=reach {
        for dx in -reach..=reach {
            let (x, y) = (dx as f32, dy as f32);
            let in_moon = x.hypot(y) <= radius;
            let in_shadow = (x - radius * 0.45).hypot(y + radius * 0.25) <= radius * 0.85;
            if in_moon && !in_shadow {
                pixels.set(cx as i32 + dx, cy as i32 + dy, Color::LightYellow);
            }
        }
    }
    let text = "HP and spell slots are back";
    let y = ((cy + radius) / 2.0) as u16 + 2;
    if y < area.bottom() {
        let x = area.x + area.width.saturating_sub(text.len() as u16) / 2;
        let shown = (t * 60.0) as usize;
        let style = Style::new().fg(Color::White).add_modifier(Modifier::BOLD);
        buf.set_string(x, y, &text[..shown.min(text.len())], style);
    }
}

#[cfg(test)]
#[path = "fx_tests.rs"]
mod tests;
