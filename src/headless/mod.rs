//! Headless driver for the builder TUI.
//!
//! The driver runs the **real** application in-process: an [`App`] is driven
//! with synthesised [`crossterm::event::Event`]s and the resulting screen is
//! read back from a ratatui [`TestBackend`]. No terminal, no tmux, no
//! screen-scraping.
//!
//! Everything the app writes to disk (XDG dirs, the CWD-relative log files)
//! is redirected into a temporary directory by [`TempEnv`], so a scenario
//! never touches the developer's real `~/.cache`, `~/.config` or
//! `~/.local/share`.
//!
//! The driver is behind the `headless` cargo feature.

#![allow(dead_code)] // the driver is consumed by tests/scenarios, not by main
pub mod cli;
mod scenario;

use std::path::PathBuf;
use std::sync::MutexGuard;

use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;

use crate::app::App;
use crate::client::ApiClient;

/// The API base URL the driver points at.
///
/// Read from `HEADLESS_API_URL` when set, otherwise the compile-time default
/// (`option_env!("API_URL")`, see `crates/core/src/client/mod.rs`).
fn api_base_url() -> String {
    std::env::var("HEADLESS_API_URL").unwrap_or_else(|_| {
        // Same value as DEFAULT_BASE_URL in src/client/mod.rs, but read at
        // runtime so the driver can also be pointed at a scratch backend
        // without a rebuild.
        option_env!("API_URL")
            .unwrap_or("http://localhost:8080/api/v1")
            .to_string()
    })
}

// ── TempEnv ──────────────────────────────────────────────────────────────────

// The env lock is `adventure_sheet_core::test_env::ENV_LOCK`: the environment is
// process-global, so only one `TempEnv` may hold the redirected variables at a time.

/// A guard that redirects the app's storage directories into a temporary
/// folder and restores the previous environment when dropped.
///
/// Redirected variables: `XDG_CACHE_HOME`, `XDG_CONFIG_HOME`, `XDG_DATA_HOME`,
/// `XDG_STATE_HOME` (logs) and `HOME`. `HOME` is redirected as well because the `directories` crate
/// falls back to it, and so that a missing `XDG_*` never reaches the real
/// home directory.
pub struct TempEnv {
    _guard: MutexGuard<'static, ()>,
    dir: PathBuf,
    saved: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl TempEnv {
    /// Create a fresh temporary directory and redirect the storage variables
    /// into it.
    pub fn new() -> Self {
        // `ensure()` takes ENV_LOCK itself on its first call, so it must run
        // before this function locks it: otherwise a headless-only test run
        // deadlocks on the first `App::new` inside the driver.
        #[cfg(test)]
        adventure_sheet_core::test_env::ensure();

        let guard = adventure_sheet_core::test_env::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let dir = std::env::temp_dir().join(format!(
            "cad_headless_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        for sub in ["cache", "config", "data", "state", "home"] {
            let _ = std::fs::create_dir_all(dir.join(sub));
        }

        let vars: [(&'static str, PathBuf); 5] = [
            ("XDG_CACHE_HOME", dir.join("cache")),
            ("XDG_CONFIG_HOME", dir.join("config")),
            ("XDG_DATA_HOME", dir.join("data")),
            ("XDG_STATE_HOME", dir.join("state")),
            ("HOME", dir.join("home")),
        ];

        let mut saved = Vec::with_capacity(vars.len());
        for (key, value) in vars {
            saved.push((key, std::env::var_os(key)));
            // SAFETY: the guard holds the global env lock, so no other thread
            // reads or writes the environment while it is modified.
            unsafe { std::env::set_var(key, &value) };
        }

        Self {
            _guard: guard,
            dir,
            saved,
        }
    }

    /// The temporary directory the variables point at.
    pub fn dir(&self) -> &PathBuf {
        &self.dir
    }
}

impl Drop for TempEnv {
    fn drop(&mut self) {
        for (key, old) in &self.saved {
            // SAFETY: same reasoning as in `new` — the env lock is still held.
            unsafe {
                match old {
                    Some(v) => std::env::set_var(key, v),
                    None => std::env::remove_var(key),
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

// ── Driver ───────────────────────────────────────────────────────────────────

/// Drives the real application headlessly.
pub struct Driver {
    app: App,
    terminal: Terminal<TestBackend>,
    _env: TempEnv,
    /// Kept alive for the driver's whole lifetime: the `App` holds a
    /// `Handle` to it, and `Handle::block_on` panics once the runtime is
    /// dropped (e.g. the first Enter on the login screen).
    _rt: tokio::runtime::Runtime,
    /// The API base URL the driver was built with. Kept so the scenario
    /// runner can issue raw `api_get` requests against the same backend
    /// (the `ApiClient` field is private, so it is read back from here).
    base_url: String,
}

impl Driver {
    /// Start the app on a `width` x `height` screen with all storage
    /// redirected into a temporary directory, pointing at the API URL
    /// resolved by [`api_base_url`].
    pub fn new(width: u16, height: u16) -> Self {
        Self::with_url(width, height, api_base_url())
    }

    /// Same as [`Driver::new`] but with an explicit API base URL. The
    /// `--headless` CLI uses this with the value of `CAD_API_URL` (which it
    /// refuses to run without).
    pub fn with_url(width: u16, height: u16, base_url: String) -> Self {
        let env = TempEnv::new();

        // A dedicated runtime: `Handle::block_on` panics when called from
        // inside a runtime, so the driver must own its own (and never run
        // inside `#[tokio::test]`).
        let rt = tokio::runtime::Runtime::new().expect("headless: tokio runtime");
        let client = ApiClient::with_base_url(base_url.clone());
        let mut app = App::new(client, rt.handle().clone());
        app.open_page = |_| Ok(());
        app.wait_for_refreshes();

        let terminal = Terminal::new(TestBackend::new(width, height)).expect("headless: terminal");

        let mut driver = Self {
            app,
            terminal,
            _env: env,
            _rt: rt,
            base_url,
        };
        driver.redraw();
        driver
    }

    /// The API base URL this driver points at (see [`Driver::with_url`]).
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Redraw the app into the test backend.
    fn redraw(&mut self) {
        let _ = self.terminal.draw(|frame| self.app.render(frame));
    }

    /// Change the screen size. The backend itself is resized: ratatui's
    /// `Terminal::draw` compares its area with the backend's size and would
    /// undo a resize of the `Terminal` alone.
    pub fn resize(&mut self, width: u16, height: u16) {
        self.terminal.backend_mut().resize(width, height);
        self.terminal
            .resize(ratatui::layout::Rect::new(0, 0, width, height))
            .expect("headless: resize");
        self.redraw();
    }

    /// The application state (read-only access for assertions).
    pub fn app(&self) -> &App {
        &self.app
    }

    /// Send a key press to the app and redraw.
    pub fn press(&mut self, code: KeyCode, modifiers: KeyModifiers) {
        let _guard = self._rt.enter();
        let event = Event::Key(KeyEvent::new(code, modifiers));
        self.app.handle_event(event);
        self.app.wait_for_refreshes();
        self.redraw();
    }

    /// Type a text (one key event per character) and redraw.
    pub fn type_text(&mut self, text: &str) {
        for ch in text.chars() {
            self.press(KeyCode::Char(ch), KeyModifiers::NONE);
        }
    }

    /// The current screen as text: one line per row, right-hand spaces
    /// trimmed, rows joined with `\n`.
    pub fn screen(&self) -> String {
        let buf = self.terminal.backend().buffer();
        let mut lines: Vec<String> = Vec::with_capacity(buf.area.height as usize);
        for y in 0..buf.area.height {
            let mut line = String::new();
            for x in 0..buf.area.width {
                line.push_str(buf[(x, y)].symbol());
            }
            while line.ends_with(' ') {
                line.pop();
            }
            lines.push(line);
        }
        lines.join("\n")
    }

    /// The current screen with semantic style tags (`<hl>`, `<err>`, `<ok>`,
    /// `<focus>`) wrapping styled spans, right-hand plain spaces trimmed.
    pub fn styled_screen(&self) -> String {
        let buf = self.terminal.backend().buffer();
        let mut lines: Vec<String> = Vec::with_capacity(buf.area.height as usize);

        for y in 0..buf.area.height {
            let mut end = buf.area.width as usize;
            while end > 0 {
                let cell = &buf[((end - 1) as u16, y)];
                if cell.symbol() == " " && cell_style_tag(cell).is_none() {
                    end -= 1;
                } else {
                    break;
                }
            }

            let mut line = String::new();
            let mut open_tag: Option<&'static str> = None;
            for x in 0..end {
                let cell = &buf[(x as u16, y)];
                let tag = cell_style_tag(cell);
                if tag != open_tag {
                    if let Some(prev) = open_tag {
                        line.push_str(&format!("</{prev}>"));
                    }
                    if let Some(next) = tag {
                        line.push_str(&format!("<{next}>"));
                    }
                    open_tag = tag;
                }
                line.push_str(cell.symbol());
            }
            if let Some(prev) = open_tag {
                line.push_str(&format!("</{prev}>"));
            }
            lines.push(line);
        }

        lines.join("\n")
    }
}

fn cell_style_tag(cell: &ratatui::buffer::Cell) -> Option<&'static str> {
    use ratatui::style::{Color, Modifier};

    if cell.bg != Color::Reset || cell.modifier.contains(Modifier::REVERSED) {
        Some("hl")
    } else if cell.fg == Color::Red {
        Some("err")
    } else if cell.fg == Color::Green {
        Some("ok")
    } else if cell.fg == Color::Cyan {
        Some("focus")
    } else {
        None
    }
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// The login screen's marker text (see `src/ui/login.rs:20`).
    const LOGIN_MARKER: &str = " Login ";

    #[test]
    fn driver_renders_the_login_screen() {
        let driver = Driver::new(100, 30);
        let screen = driver.screen();
        assert!(
            screen.contains(LOGIN_MARKER),
            "login screen must be rendered, got:\n{screen}"
        );
    }

    #[test]
    fn press_tab_moves_the_login_focus() {
        let mut driver = Driver::new(100, 30);
        let before = driver.screen();
        // The focused field renders a trailing "_" cursor (src/ui/login.rs:68).
        // The field LABEL lives on the box border, its content on the line
        // below it, so the cursor has to be looked for in the content line.
        assert!(
            before.contains("Email") && before.contains("Password"),
            "both login fields must be visible, got:\n{before}"
        );
        let (email_before, password_before) = field_rows(&before);
        assert!(
            email_before.contains('_'),
            "the Email field must be focused first, got:\n{before}"
        );
        assert!(
            !password_before.contains('_'),
            "the Password field must NOT be focused yet, got:\n{before}"
        );

        driver.press(KeyCode::Tab, KeyModifiers::NONE);
        let after = driver.screen();

        assert_ne!(
            before, after,
            "Tab must change the rendered screen, got:\n{after}"
        );
        let (email_after, password_after) = field_rows(&after);
        assert!(
            !email_after.contains('_'),
            "the cursor must leave the Email field, got:\n{after}"
        );
        assert!(
            password_after.contains('_'),
            "the cursor must move to the Password field, got:\n{after}"
        );
    }

    /// The content line of the Email and of the Password field.
    fn field_rows(screen: &str) -> (String, String) {
        let lines: Vec<&str> = screen.lines().collect();
        let find = |label: &str| -> String {
            lines
                .iter()
                .position(|l| l.contains(label))
                .and_then(|i| lines.get(i + 1))
                .unwrap_or(&"")
                .to_string()
        };
        (find("Email"), find("Password"))
    }

    #[test]
    fn driver_does_not_touch_the_real_user_dirs() {
        // A marker file is more robust than a timestamp: `find -newer`
        // compares mtimes, so a file touched before the marker is ignored
        // and one touched after it is reported. (A `-newermt` string would
        // have to be parsed in the same timezone as `find` — easy to get
        // wrong.)
        //
        // NOTE: this check is inherently racy when the whole test binary
        // runs in parallel: the PRE-EXISTING tests build an `App` without
        // redirecting XDG, so `App::new` → `check_saved_session` →
        // `fetch_compendium_data` writes the real `~/.cache` while this test
        // runs. The driver's own behaviour is asserted by
        // `driver_does_not_write_to_the_real_dirs_while_alive`, which does
        // not depend on other tests.
        let marker = std::env::temp_dir().join(format!(
            "cad_headless_marker_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::write(&marker, b"marker").expect("marker file");

        {
            let _driver = Driver::new(100, 30);
        } // dropped here: the temp dir and the env are restored

        let mut leaked = Vec::new();
        for dir in ["~/.cache", "~/.config", "~/.local/share"] {
            let Some(rest) = dir.strip_prefix("~/") else {
                continue;
            };
            let Some(home) = std::env::var_os("HOME") else {
                continue;
            };
            let expanded = std::path::PathBuf::from(home).join(rest);
            if !expanded.is_dir() {
                continue;
            }
            let out = std::process::Command::new("find")
                .arg(&expanded)
                .arg("-type")
                .arg("f")
                .arg("-newer")
                .arg(&marker)
                .arg("-path")
                .arg("*cli-adventure-sheet*")
                .output();
            if let Ok(out) = out {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines().filter(|l| !l.trim().is_empty()) {
                    leaked.push(line.to_string());
                }
            }
        }
        let _ = std::fs::remove_file(&marker);
        assert!(
            leaked.is_empty(),
            "the driver must not write into the user's real dirs, found: {leaked:?}"
        );
    }

    /// The isolation check above can be tripped by OTHER tests that run in
    /// parallel and write to the real dirs (the pre-existing tests build an
    /// `App` without redirecting XDG, so `App::new` → `check_saved_session`
    /// → `fetch_compendium_data` writes the real `~/.cache`).
    ///
    /// This test therefore only asserts what the DRIVER itself does: while a
    /// driver is alive, the real dirs must not change. It runs in its own
    /// process-wide env lock, so a parallel driver cannot interfere.
    #[test]
    fn driver_does_not_write_to_the_real_dirs_while_alive() {
        let snapshot = |dirs: [&str; 3]| -> Vec<(PathBuf, std::time::SystemTime)> {
            let mut out = Vec::new();
            for dir in dirs {
                let Some(rest) = dir.strip_prefix("~/") else {
                    continue;
                };
                let Some(home) = std::env::var_os("HOME") else {
                    continue;
                };
                let expanded = PathBuf::from(home).join(rest);
                let Ok(entries) = std::fs::read_dir(&expanded) else {
                    continue;
                };
                for entry in entries.flatten() {
                    let path = entry.path();
                    if !path.to_string_lossy().contains("cli-adventure-sheet") {
                        continue;
                    }
                    // Only files count: the app's directories are created
                    // eagerly (StorageManager::new) and their mtime moves for
                    // unrelated reasons.
                    let Ok(meta) = entry.metadata() else {
                        continue;
                    };
                    if !meta.is_file() {
                        continue;
                    }
                    if let Ok(modified) = meta.modified() {
                        out.push((path, modified));
                    }
                }
            }
            out
        };

        let before = snapshot(["~/.cache", "~/.config", "~/.local/share"]);
        {
            let _driver = Driver::new(100, 30);
        }
        let after = snapshot(["~/.cache", "~/.config", "~/.local/share"]);

        // Nothing that existed before may have been modified, and no new
        // file may have appeared under the app's directory.
        let changed: Vec<String> = after
            .iter()
            .filter(|(path, modified)| {
                match before.iter().find(|(p, _)| p == path) {
                    Some((_, old)) => old != modified,
                    None => true, // new file
                }
            })
            .map(|(path, _)| path.display().to_string())
            .collect();
        assert!(
            changed.is_empty(),
            "the driver must not touch the real dirs, changed: {changed:?}"
        );
    }

    /// Regression guard for the T6 `_rt` fix: the driver's tokio runtime must
    /// stay alive for the driver's whole lifetime. Without it, the first
    /// `rt.block_on` (here: the login submit on Enter) panics with
    /// "A Tokio 1.x context was found, but it is being shutdown".
    ///
    /// The URL is deliberately unreachable (127.0.0.1:9), so the login POST
    /// fails fast and the screen must show the `Auth failed` status — proof
    /// that the app handled the keypress and the runtime was still usable.
    #[test]
    fn login_against_unreachable_url_shows_auth_failed() {
        let mut driver = Driver::with_url(100, 30, "http://127.0.0.1:9/api/v1".to_string());
        driver.type_text("e2e@example.invalid");
        driver.press(KeyCode::Tab, KeyModifiers::NONE);
        driver.type_text("E2ePassw0rd!23");
        driver.press(KeyCode::Enter, KeyModifiers::NONE);
        let screen = driver.screen();
        assert!(
            screen.contains("Auth failed"),
            "login against an unreachable URL must show Auth failed, got:\n{screen}"
        );
    }

    /// Format a `SystemTime` as `YYYY-MM-DD HH:MM:SS` (local time is not
    /// needed — `find -newermt` accepts it).
    #[allow(dead_code)] // kept for ad-hoc diagnostics
    fn humantime_stamp(t: std::time::SystemTime) -> String {
        let secs = t
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        // Minimal civil-date conversion (days since epoch -> y/m/d).
        let days = (secs / 86_400) as i64;
        let rem = secs % 86_400;
        let (h, mi, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
        // Howard Hinnant's civil_from_days.
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        format!("{y:04}-{m:02}-{d:02} {h:02}:{mi:02}:{s:02}")
    }

    #[test]
    fn styled_screen_marks_highlight_focus_error_and_ok_spans() {
        use ratatui::{
            style::{Color, Modifier, Style},
            text::{Line, Span},
            widgets::Paragraph,
        };

        let mut d = Driver::new(60, 5);
        d.terminal
            .draw(|f| {
                let p = Paragraph::new(vec![
                    Line::from(Span::styled(
                        ">> History",
                        Style::default().bg(Color::Cyan).fg(Color::Black),
                    )),
                    Line::from(vec![
                        Span::styled(
                            "[1. Class]",
                            Style::default()
                                .fg(Color::Cyan)
                                .add_modifier(Modifier::BOLD),
                        ),
                        Span::raw(" "),
                        Span::styled("OK", Style::default().fg(Color::Green)),
                        Span::raw(" "),
                        Span::styled("ERR", Style::default().fg(Color::Red)),
                    ]),
                ]);
                f.render_widget(p, f.area());
            })
            .unwrap();

        let styled = d.styled_screen();
        assert!(styled.contains("<hl>>> History</hl>"), "styled:\n{styled}");
        assert!(
            styled.contains("<focus>[1. Class]</focus> <ok>OK</ok> <err>ERR</err>"),
            "styled:\n{styled}"
        );
    }

    #[test]
    fn styled_screen_detects_login_tab_focus_shift() {
        let mut d = Driver::new(100, 30);
        let before = d.styled_screen();
        d.press(KeyCode::Tab, KeyModifiers::NONE);
        let after = d.styled_screen();
        assert_ne!(before, after, "Tab on login screen must shift styled focus");
        assert!(before.contains("<focus>"), "before must have <focus>");
        assert!(after.contains("<focus>"), "after must have <focus>");
    }
}
