//! Scenario parser and runner.
//!
//! A scenario is a plain-text file, one command per line:
//!
//! ```text
//! # comment — ignored, as are blank lines
//! size 100 30          ; only valid before the first key/type command
//! key Enter            ; Enter, Tab, BackTab, Esc, Backspace, Delete, Up,
//! key q                ; Down, Left, Right, Home, End, PageUp, PageDown,
//! key +                ; Space, one literal character, or Ctrl+<letter>
//! key Ctrl+a
//! type "teks"          ; double-quoted, escapes: \" \\ \n
//! expect "teks"        ; substring must be in screen()
//! expect_not "teks"    ; substring must NOT be in screen()
//! expect_styled "teks" ; substring must be in styled_screen() (<hl>, <err>, <ok>, <focus>)
//! expect_not_styled "teks" ; substring must NOT be in styled_screen()
//! dump                 ; append screen() to the report log
//! dump_styled          ; append styled_screen() to the report log
//! api_get /path        ; GET base_url+path with the app's session token;
//!                       ; body JSON becomes the "last response" (1 check)
//! expect_json /p "v"   ; JSON pointer on the last response == literal JSON
//! newest_character     ; api_get /characters, newest created_at -> {id}
//! ```
//!
//! `{name}` variables are substituted in string arguments and paths; an
//! unknown variable is a FAIL (fail-fast), never a panic.
//!
//! The whole file is parsed before anything runs: an unknown command, an
//! unterminated string, an invalid `expect_json` literal, or a bad argument
//! is an error that names the line number, and NO command is executed.
//!
//! The runner stops at the first failed check (fail-fast) and records the
//! screen at that moment plus the last five executed commands in the log.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::time::Duration;

use chrono::{DateTime, Utc};
use crossterm::event::{KeyCode, KeyModifiers};
use serde_json::Value;

use super::Driver;

// ── Keys ─────────────────────────────────────────────────────────────────────

/// A named key of the `key` command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NamedKey {
    Enter,
    Tab,
    BackTab,
    Esc,
    Backspace,
    Delete,
    Up,
    Down,
    Left,
    Right,
    Home,
    End,
    PageUp,
    PageDown,
    Space,
}

impl NamedKey {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "Enter" => Self::Enter,
            "Tab" => Self::Tab,
            "BackTab" => Self::BackTab,
            "Esc" => Self::Esc,
            "Backspace" => Self::Backspace,
            "Delete" => Self::Delete,
            "Up" => Self::Up,
            "Down" => Self::Down,
            "Left" => Self::Left,
            "Right" => Self::Right,
            "Home" => Self::Home,
            "End" => Self::End,
            "PageUp" => Self::PageUp,
            "PageDown" => Self::PageDown,
            "Space" => Self::Space,
            _ => return None,
        })
    }

    fn code(self) -> KeyCode {
        match self {
            Self::Enter => KeyCode::Enter,
            Self::Tab => KeyCode::Tab,
            Self::BackTab => KeyCode::BackTab,
            Self::Esc => KeyCode::Esc,
            Self::Backspace => KeyCode::Backspace,
            Self::Delete => KeyCode::Delete,
            Self::Up => KeyCode::Up,
            Self::Down => KeyCode::Down,
            Self::Left => KeyCode::Left,
            Self::Right => KeyCode::Right,
            Self::Home => KeyCode::Home,
            Self::End => KeyCode::End,
            Self::PageUp => KeyCode::PageUp,
            Self::PageDown => KeyCode::PageDown,
            Self::Space => KeyCode::Char(' '),
        }
    }

    fn display(self) -> String {
        match self {
            Self::Enter => "Enter",
            Self::Tab => "Tab",
            Self::BackTab => "BackTab",
            Self::Esc => "Esc",
            Self::Backspace => "Backspace",
            Self::Delete => "Delete",
            Self::Up => "Up",
            Self::Down => "Down",
            Self::Left => "Left",
            Self::Right => "Right",
            Self::Home => "Home",
            Self::End => "End",
            Self::PageUp => "PageUp",
            Self::PageDown => "PageDown",
            Self::Space => "Space",
        }
        .to_string()
    }
}

/// A key as written in a `key` command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    /// One of the named keys.
    Named(NamedKey),
    /// A single literal character (`key +`, `key q`).
    Char(char),
    /// `Ctrl+<letter>`.
    Ctrl(char),
}

impl Key {
    fn parse(token: &str) -> Result<Self, String> {
        if let Some(rest) = token.strip_prefix("Ctrl+") {
            let mut chars = rest.chars();
            if let (Some(letter), None) = (chars.next(), chars.next())
                && letter.is_ascii_alphabetic()
            {
                return Ok(Self::Ctrl(letter));
            }
            return Err(format!(
                "\"Ctrl+\" mengharapkan tepat satu huruf alfabet, dapat \"{token}\""
            ));
        }
        if let Some(named) = NamedKey::parse(token) {
            return Ok(Self::Named(named));
        }
        let mut chars = token.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            return Ok(Self::Char(ch));
        }
        Err(format!("key tidak dikenal: \"{token}\""))
    }

    fn code(&self) -> KeyCode {
        match self {
            Self::Named(named) => named.code(),
            Self::Char(ch) => KeyCode::Char(*ch),
            Self::Ctrl(ch) => KeyCode::Char(*ch),
        }
    }

    fn modifiers(&self) -> KeyModifiers {
        match self {
            Self::Ctrl(_) => KeyModifiers::CONTROL,
            _ => KeyModifiers::NONE,
        }
    }

    fn display(&self) -> String {
        match self {
            Self::Named(named) => named.display(),
            Self::Char(ch) => ch.to_string(),
            Self::Ctrl(ch) => format!("Ctrl+{ch}"),
        }
    }
}

// ── Commands / scenario ──────────────────────────────────────────────────────

/// One parsed command, with its 1-based line number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Key {
        line: usize,
        key: Key,
    },
    Type {
        line: usize,
        text: String,
    },
    Expect {
        line: usize,
        text: String,
    },
    ExpectNot {
        line: usize,
        text: String,
    },
    ExpectStyled {
        line: usize,
        text: String,
    },
    ExpectNotStyled {
        line: usize,
        text: String,
    },
    Dump {
        line: usize,
    },
    DumpStyled {
        line: usize,
    },
    Size {
        line: usize,
        width: u16,
        height: u16,
    },
    ApiGet {
        line: usize,
        path: String,
    },
    ExpectJson {
        line: usize,
        pointer: String,
        literal_raw: String,
    },
    NewestCharacter {
        line: usize,
    },
}

impl Command {
    pub fn line(&self) -> usize {
        match self {
            Self::Key { line, .. }
            | Self::Type { line, .. }
            | Self::Expect { line, .. }
            | Self::ExpectNot { line, .. }
            | Self::ExpectStyled { line, .. }
            | Self::ExpectNotStyled { line, .. }
            | Self::Dump { line }
            | Self::DumpStyled { line }
            | Self::Size { line, .. }
            | Self::ApiGet { line, .. }
            | Self::ExpectJson { line, .. }
            | Self::NewestCharacter { line } => *line,
        }
    }

    /// The command as written (for the report log).
    pub fn display(&self) -> String {
        match self {
            Self::Key { key, .. } => format!("key {}", key.display()),
            Self::Type { text, .. } => format!("type {text:?}"),
            Self::Expect { text, .. } => format!("expect {text:?}"),
            Self::ExpectNot { text, .. } => format!("expect_not {text:?}"),
            Self::ExpectStyled { text, .. } => format!("expect_styled {text:?}"),
            Self::ExpectNotStyled { text, .. } => format!("expect_not_styled {text:?}"),
            Self::Dump { .. } => "dump".to_string(),
            Self::DumpStyled { .. } => "dump_styled".to_string(),
            Self::Size { width, height, .. } => format!("size {width} {height}"),
            Self::ApiGet { path, .. } => format!("api_get {path}"),
            Self::ExpectJson {
                pointer,
                literal_raw,
                ..
            } => format!("expect_json {pointer} {literal_raw}"),
            Self::NewestCharacter { .. } => "newest_character".to_string(),
        }
    }
}

/// A fully parsed scenario.
#[derive(Debug, Clone, Default)]
pub struct Scenario {
    commands: Vec<Command>,
}

impl Scenario {
    pub fn commands(&self) -> &[Command] {
        &self.commands
    }
}

// ── Parser ───────────────────────────────────────────────────────────────────

/// Parse a whole scenario file.
///
/// Blank lines and lines starting with `#` are ignored. Any error message
/// names the 1-based line number; on error NO command is available to run.
pub fn parse(source: &str) -> Result<Scenario, String> {
    let mut commands: Vec<Command> = Vec::new();
    let mut seen_input = false; // a key/type command already appeared

    for (idx, raw) in source.lines().enumerate() {
        let line = idx + 1;
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let (word, rest) = match trimmed.split_once(char::is_whitespace) {
            Some((word, rest)) => (word, rest.trim()),
            None => (trimmed, ""),
        };

        match word {
            "key" => {
                if rest.is_empty() {
                    return Err(line_err(line, "\"key\" membutuhkan satu argumen"));
                }
                if rest.contains(char::is_whitespace) {
                    return Err(line_err(line, "\"key\" hanya menerima satu token"));
                }
                let key = Key::parse(rest).map_err(|e| line_err(line, &e))?;
                seen_input = true;
                commands.push(Command::Key { line, key });
            }
            "type" | "expect" | "expect_not" | "expect_styled" | "expect_not_styled" => {
                let (text, after) = parse_quoted(rest, line)?;
                if !after.is_empty() {
                    return Err(line_err(
                        line,
                        &format!("argumen berlebih setelah string: \"{after}\""),
                    ));
                }
                if word == "type" {
                    seen_input = true;
                }
                let cmd = match word {
                    "type" => Command::Type { line, text },
                    "expect" => Command::Expect { line, text },
                    "expect_not" => Command::ExpectNot { line, text },
                    "expect_styled" => Command::ExpectStyled { line, text },
                    _ => Command::ExpectNotStyled { line, text },
                };
                commands.push(cmd);
            }
            "dump" => {
                if !rest.is_empty() {
                    return Err(line_err(line, "\"dump\" tidak menerima argumen"));
                }
                commands.push(Command::Dump { line });
            }
            "dump_styled" => {
                if !rest.is_empty() {
                    return Err(line_err(line, "\"dump_styled\" tidak menerima argumen"));
                }
                commands.push(Command::DumpStyled { line });
            }
            "api_get" => {
                if rest.is_empty() {
                    return Err(line_err(line, "\"api_get\" membutuhkan argumen path"));
                }
                if rest.contains(char::is_whitespace) {
                    return Err(line_err(line, "\"api_get\" hanya menerima satu path"));
                }
                if !rest.starts_with('/') {
                    return Err(line_err(line, "path api_get harus diawali \"/\""));
                }
                commands.push(Command::ApiGet {
                    line,
                    path: rest.to_string(),
                });
            }
            "expect_json" => {
                let (pointer, literal) = rest.split_once(char::is_whitespace).ok_or_else(|| {
                    line_err(line, "expect_json membutuhkan /pointer dan literal JSON")
                })?;
                if !pointer.starts_with('/') {
                    return Err(line_err(line, "pointer expect_json harus diawali \"/\""));
                }
                // The literal must be valid JSON before anything runs.
                let _: Value = serde_json::from_str(literal)
                    .map_err(|e| line_err(line, &format!("literal bukan JSON valid: {e}")))?;
                commands.push(Command::ExpectJson {
                    line,
                    pointer: pointer.to_string(),
                    literal_raw: literal.to_string(),
                });
            }
            "newest_character" => {
                if !rest.is_empty() {
                    return Err(line_err(
                        line,
                        "\"newest_character\" tidak menerima argumen",
                    ));
                }
                commands.push(Command::NewestCharacter { line });
            }
            "size" => {
                if seen_input {
                    return Err(line_err(
                        line,
                        "\"size\" hanya valid sebelum perintah key/type",
                    ));
                }
                let mut parts = rest.split_whitespace();
                let (Some(width), Some(height), None) = (parts.next(), parts.next(), parts.next())
                else {
                    return Err(line_err(line, "\"size W H\" membutuhkan dua bilangan"));
                };
                let width: u16 = width
                    .parse()
                    .map_err(|_| line_err(line, &format!("lebar \"{width}\" bukan bilangan")))?;
                let height: u16 = height
                    .parse()
                    .map_err(|_| line_err(line, &format!("tinggi \"{height}\" bukan bilangan")))?;
                commands.push(Command::Size {
                    line,
                    width,
                    height,
                });
            }
            other => {
                return Err(line_err(
                    line,
                    &format!("perintah tak dikenal: \"{other}\""),
                ));
            }
        }
    }

    Ok(Scenario { commands })
}

fn line_err(line: usize, msg: &str) -> String {
    format!("baris {line}: {msg}")
}

/// Parse `"...text..."` at the start of `input`, honouring the escapes `\"`,
/// `\\` and `\n`. Returns the decoded text and whatever follows the closing
/// quote.
fn parse_quoted(input: &str, line: usize) -> Result<(String, &str), String> {
    let rest = input
        .strip_prefix('"')
        .ok_or_else(|| line_err(line, "string harus dibuka dengan \""))?;

    let mut out = String::new();
    let mut chars = rest.char_indices();
    while let Some((i, ch)) = chars.next() {
        match ch {
            '"' => return Ok((out, &rest[i + 1..])),
            '\\' => {
                let Some((_, escaped)) = chars.next() else {
                    return Err(line_err(
                        line,
                        "string tak tertutup: escape tunggal di akhir baris",
                    ));
                };
                match escaped {
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'n' => out.push('\n'),
                    other => {
                        return Err(line_err(line, &format!("escape \\{other} tidak dikenal")));
                    }
                }
            }
            ch => out.push(ch),
        }
    }
    Err(line_err(
        line,
        "string tak tertutup: tanda kutip penutup tidak ditemukan",
    ))
}

// ── Runner ───────────────────────────────────────────────────────────────────

/// The outcome of running a scenario against a driver.
#[derive(Debug, Default)]
pub struct Report {
    /// Number of checks that were evaluated (expect/expect_not/api_get/
    /// expect_json/newest_character).
    pub checks: usize,
    /// Number of failed checks (at most 1: the runner is fail-fast).
    pub failures: usize,
    /// Human-readable log: PASS/FAIL lines, dumps, and the fail-fast details.
    pub log: String,
}

impl Report {
    pub fn summary(&self) -> String {
        format!("checks: {} failures: {}", self.checks, self.failures)
    }
}

/// Substitute `{name}` variables in `text` using `vars`. An unknown variable
/// (or an invalid name) is an error; a `{` with no closing `}` is left as-is.
fn sub(text: &str, vars: &HashMap<String, String>) -> Result<String, String> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            if let Some(close) = chars[i..].iter().position(|&c| c == '}') {
                let name: String = chars[i + 1..i + close].iter().collect();
                if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    return Err(format!("invalid variable name: {{{name}}}"));
                }
                match vars.get(name.as_str()) {
                    Some(v) => {
                        out.push_str(v);
                        i += close + 1;
                        continue;
                    }
                    None => return Err(format!("unknown variable: {{{name}}}")),
                }
            } else {
                out.push('{');
                i += 1;
                continue;
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    Ok(out)
}

/// Issue a GET against `base_url + path` using the app's session token, on
/// the driver's runtime. Returns `(ok, detail, json_body)`.
fn do_api_get(
    http: &reqwest::Client,
    rt: &tokio::runtime::Handle,
    base_url: &str,
    token: Option<&str>,
    path: &str,
) -> (bool, String, Option<Value>) {
    let url = format!("{base_url}{path}");
    let res = rt.block_on(async {
        let mut req = http.get(&url);
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        match req.send().await {
            Ok(resp) => {
                let status = resp.status().as_u16();
                let body = resp.text().await.unwrap_or_default();
                Ok((status, body))
            }
            Err(e) => Err(e.to_string()),
        }
    });
    match res {
        Ok((status, body)) => {
            if (200..300).contains(&status) {
                match serde_json::from_str::<Value>(&body) {
                    Ok(v) => (true, String::new(), Some(v)),
                    Err(e) => (
                        false,
                        format!("status {status}: body is not valid JSON: {e}"),
                        None,
                    ),
                }
            } else {
                let preview: String = body.chars().take(200).collect();
                (false, format!("status {status}, body: {preview}"), None)
            }
        }
        Err(e) => (false, format!("network error: {e}"), None),
    }
}

/// Run a parsed scenario against a driver, one command at a time.
///
/// Fail-fast: on the first failed check the screen at that moment and the
/// last five executed commands are appended to the log, and the runner
/// stops with `failures == 1`.
pub fn run(driver: &mut Driver, scenario: &Scenario) -> Report {
    let mut report = Report::default();
    let mut executed: Vec<&Command> = Vec::new();
    let mut vars: HashMap<String, String> = HashMap::new();
    let mut last_response: Option<Value> = None;
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .unwrap_or_default();

    for cmd in &scenario.commands {
        executed.push(cmd);

        // None = not a check; Some((passed, detail)).
        let check: Option<(bool, String)> = match cmd {
            Command::Key { key, .. } => {
                driver.press(key.code(), key.modifiers());
                None
            }
            Command::Type { text, .. } => match sub(text, &vars) {
                Err(e) => Some((false, e)),
                Ok(t) => {
                    driver.type_text(&t);
                    None
                }
            },
            Command::Expect { text, .. } => match sub(text, &vars) {
                Err(e) => Some((false, e)),
                Ok(t) => Some((driver.screen().contains(&t), String::new())),
            },
            Command::ExpectNot { text, .. } => match sub(text, &vars) {
                Err(e) => Some((false, e)),
                Ok(t) => Some((!driver.screen().contains(&t), String::new())),
            },
            Command::ExpectStyled { text, .. } => match sub(text, &vars) {
                Err(e) => Some((false, e)),
                Ok(t) => Some((driver.styled_screen().contains(&t), String::new())),
            },
            Command::ExpectNotStyled { text, .. } => match sub(text, &vars) {
                Err(e) => Some((false, e)),
                Ok(t) => Some((!driver.styled_screen().contains(&t), String::new())),
            },
            Command::Dump { line, .. } => {
                let screen = driver.screen();
                let _ = writeln!(report.log, "dump (baris {line}):");
                for row in screen.lines() {
                    let _ = writeln!(report.log, "  {row}");
                }
                None
            }
            Command::DumpStyled { line, .. } => {
                let screen = driver.styled_screen();
                let _ = writeln!(report.log, "dump_styled (baris {line}):");
                for row in screen.lines() {
                    let _ = writeln!(report.log, "  {row}");
                }
                None
            }
            Command::Size { width, height, .. } => {
                driver.resize(*width, *height);
                None
            }
            Command::ApiGet { path, .. } => match sub(path, &vars) {
                Err(e) => Some((false, e)),
                Ok(p) => {
                    let rt = driver.app().rt.clone();
                    let base_url = driver.base_url().to_string();
                    let token = driver.app().storage.load_session().token;
                    let (passed, detail, value) =
                        do_api_get(&http, &rt, &base_url, token.as_deref(), &p);
                    last_response = value;
                    Some((passed, detail))
                }
            },
            Command::ExpectJson {
                pointer,
                literal_raw,
                ..
            } => match sub(pointer, &vars) {
                Err(e) => Some((false, e)),
                Ok(ptr) => {
                    let literal: Value =
                        serde_json::from_str(literal_raw).expect("validated at parse time");
                    match &last_response {
                        None => Some((false, "no previous api_get".to_string())),
                        Some(v) => match v.pointer(&ptr) {
                            None => {
                                Some((false, format!("pointer {ptr} not found in last response")))
                            }
                            Some(found) => Some((
                                found == &literal,
                                if found == &literal {
                                    String::new()
                                } else {
                                    format!("pointer {ptr}: found {found}, expected {literal}")
                                },
                            )),
                        },
                    }
                }
            },
            Command::NewestCharacter { .. } => {
                let rt = driver.app().rt.clone();
                let base_url = driver.base_url().to_string();
                let token = driver.app().storage.load_session().token;
                let (passed, detail, value) =
                    do_api_get(&http, &rt, &base_url, token.as_deref(), "/characters");
                match (passed, value) {
                    (false, _) => Some((false, detail)),
                    (true, Some(Value::Array(items))) if !items.is_empty() => {
                        let mut best: Option<(DateTime<Utc>, &Value)> = None;
                        for item in &items {
                            let Some(created) = item.get("created_at").and_then(|v| v.as_str())
                            else {
                                continue;
                            };
                            let Ok(dt) = DateTime::parse_from_rfc3339(created) else {
                                continue;
                            };
                            let dt = dt.with_timezone(&Utc);
                            if best.as_ref().is_none_or(|(b, _)| dt > *b) {
                                best = Some((dt, item));
                            }
                        }
                        // Resolve the id while `best` still borrows `items`,
                        // then move `items` into the last response.
                        let (ok, detail, id) = match best {
                            Some((_, item)) => {
                                match item.get("id").and_then(|v| v.as_str()).map(str::to_string) {
                                    Some(id) => (true, String::new(), Some(id)),
                                    None => (
                                        false,
                                        "newest character has no parseable id field".to_string(),
                                        None,
                                    ),
                                }
                            }
                            None => (
                                false,
                                "no character has a parseable created_at (RFC 3339)".to_string(),
                                None,
                            ),
                        };
                        last_response = Some(Value::Array(items));
                        if let Some(id) = id {
                            vars.insert("id".to_string(), id);
                        }
                        Some((ok, detail))
                    }
                    (true, _) => Some((false, "response is not a non-empty array".to_string())),
                }
            }
        };

        let Some((passed, detail)) = check else {
            continue;
        };

        report.checks += 1;
        let line = cmd.line();
        if passed {
            report
                .log
                .push_str(&format!("PASS baris {line}: {}\n", cmd.display()));
            continue;
        }

        // Fail-fast.
        report.failures += 1;
        report
            .log
            .push_str(&format!("FAIL baris {line}: {}\n", cmd.display()));
        if !detail.is_empty() {
            report.log.push_str(&format!("  {detail}\n"));
        }
        let _ = writeln!(report.log, "layar saat gagal (baris {line}):");
        for row in driver.screen().lines() {
            let _ = writeln!(report.log, "  {row}");
        }
        if matches!(
            cmd,
            Command::ExpectStyled { .. } | Command::ExpectNotStyled { .. }
        ) {
            let _ = writeln!(report.log, "layar bergaya saat gagal (baris {line}):");
            for row in driver.styled_screen().lines() {
                let _ = writeln!(report.log, "  {row}");
            }
        }
        let _ = writeln!(report.log, "5 perintah terakhir yang dieksekusi:");
        for prev in executed.iter().rev().take(5).rev() {
            let _ = writeln!(report.log, "  baris {}: {}", prev.line(), prev.display());
        }
        break;
    }

    report
}

// ── Tests ────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── Parser: one test per command ──

    #[test]
    fn parse_key_named() {
        let source = "key Enter\n\
                      key Tab\n\
                      key BackTab\n\
                      key Esc\n\
                      key Backspace\n\
                      key Delete\n\
                      key Up\n\
                      key Down\n\
                      key Left\n\
                      key Right\n\
                      key Home\n\
                      key End\n\
                      key PageUp\n\
                      key PageDown\n\
                      key Space\n";
        let s = parse(source).unwrap();
        assert_eq!(s.commands().len(), 15);
        assert_eq!(
            s.commands()[0],
            Command::Key {
                line: 1,
                key: Key::Named(NamedKey::Enter)
            }
        );
        assert_eq!(
            s.commands()[14],
            Command::Key {
                line: 15,
                key: Key::Named(NamedKey::Space)
            }
        );
    }

    #[test]
    fn parse_key_literal_char() {
        let s = parse("key +\nkey q\n").unwrap();
        assert_eq!(
            s.commands()[0],
            Command::Key {
                line: 1,
                key: Key::Char('+')
            }
        );
        assert_eq!(
            s.commands()[1],
            Command::Key {
                line: 2,
                key: Key::Char('q')
            }
        );
    }

    #[test]
    fn parse_key_ctrl() {
        let s = parse("key Ctrl+a\nkey Ctrl+Z\n").unwrap();
        assert_eq!(
            s.commands()[0],
            Command::Key {
                line: 1,
                key: Key::Ctrl('a')
            }
        );
        assert_eq!(
            s.commands()[1],
            Command::Key {
                line: 2,
                key: Key::Ctrl('Z')
            }
        );
    }

    #[test]
    fn parse_type_with_escapes() {
        // The Rust source literal encodes the scenario line:
        //   type "a\"b\\c\nd"
        let s = parse("type \"a\\\"b\\\\c\\nd\"\n").unwrap();
        assert_eq!(
            s.commands()[0],
            Command::Type {
                line: 1,
                text: "a\"b\\c\nd".to_string()
            }
        );
    }

    #[test]
    fn parse_expect() {
        let s = parse("expect \" Login \"\n").unwrap();
        assert_eq!(
            s.commands()[0],
            Command::Expect {
                line: 1,
                text: " Login ".to_string()
            }
        );
    }

    #[test]
    fn parse_expect_not() {
        let s = parse("expect_not \"XYZ-TIDAK-ADA\"\n").unwrap();
        assert_eq!(
            s.commands()[0],
            Command::ExpectNot {
                line: 1,
                text: "XYZ-TIDAK-ADA".to_string()
            }
        );
    }

    #[test]
    fn parse_dump() {
        let s = parse("dump\n").unwrap();
        assert_eq!(s.commands()[0], Command::Dump { line: 1 });
    }

    #[test]
    fn parse_size() {
        let s = parse("size 80 24\n").unwrap();
        assert_eq!(
            s.commands()[0],
            Command::Size {
                line: 1,
                width: 80,
                height: 24
            }
        );
    }

    #[test]
    fn parse_ignores_blank_lines_and_comments() {
        let source = "# komentar pembuka\n\n   \nkey Enter\n# komentar lagi\n";
        let s = parse(source).unwrap();
        assert_eq!(s.commands().len(), 1);
        assert_eq!(
            s.commands()[0],
            Command::Key {
                line: 4,
                key: Key::Named(NamedKey::Enter)
            }
        );
    }

    // ── Parser: errors must name the right line ──

    #[test]
    fn parse_error_unknown_command_names_the_line() {
        let err = parse("key Enter\nflying 12\n").unwrap_err();
        assert!(
            err.contains("baris 2"),
            "harus menyebut baris 2, dapat: {err}"
        );
        assert!(
            err.contains("flying"),
            "harus menyebut perintah yang tak dikenal, dapat: {err}"
        );
    }

    #[test]
    fn parse_error_unclosed_string_names_the_line() {
        let err = parse("key Enter\ntype \"tak tertutup\n").unwrap_err();
        assert!(
            err.contains("baris 2"),
            "harus menyebut baris 2, dapat: {err}"
        );
        assert!(
            err.contains("tak tertutup"),
            "harus menyebut string tak tertutup, dapat: {err}"
        );
    }

    #[test]
    fn parse_error_size_after_key_names_the_line() {
        let err = parse("size 80 24\nkey Enter\nsize 100 30\n").unwrap_err();
        assert!(
            err.contains("baris 3"),
            "harus menyebut baris 3, dapat: {err}"
        );
    }

    // ── Runner ──

    #[test]
    fn scenario_passes_on_the_login_screen() {
        let mut driver = Driver::new(100, 30);
        let scenario = parse(
            "# skenario lulus di layar login\n\
             expect \" Login \"\n\
             key Tab\n\
             expect_not \"XYZ-TIDAK-ADA\"\n",
        )
        .unwrap();

        let report = run(&mut driver, &scenario);

        assert_eq!(report.failures, 0, "log:\n{}", report.log);
        assert_eq!(report.checks, 2, "log:\n{}", report.log);
        assert!(report.log.contains("PASS baris 2"), "log:\n{}", report.log);
        assert!(report.log.contains("PASS baris 4"), "log:\n{}", report.log);
        assert_eq!(report.summary(), "checks: 2 failures: 0");
    }

    /// Size of the area the screen was drawn into.
    fn drawn_size(driver: &Driver) -> (u16, u16) {
        let area = driver.terminal.backend().buffer().area;
        (area.width, area.height)
    }

    #[test]
    fn size_command_changes_the_drawn_screen_and_survives_a_key() {
        let mut driver = Driver::new(100, 30);
        let scenario =
            parse("size 120 40\nexpect \" Login \"\nkey Tab\nexpect \" Login \"\n").unwrap();

        let report = run(&mut driver, &scenario);

        assert_eq!(report.failures, 0, "log:\n{}", report.log);
        assert_eq!(drawn_size(&driver), (120, 40));
        assert_eq!(driver.screen().split('\n').count(), 40);
    }

    #[test]
    fn size_command_can_shrink_the_screen() {
        let mut driver = Driver::new(100, 30);
        let scenario = parse("size 80 24\nexpect \" Login \"\nkey Tab\n").unwrap();

        let report = run(&mut driver, &scenario);

        assert_eq!(report.failures, 0, "log:\n{}", report.log);
        assert_eq!(drawn_size(&driver), (80, 24));
        assert_eq!(driver.screen().split('\n').count(), 24);
    }

    #[test]
    fn scenario_fails_fast_and_dumps_the_screen() {
        let mut driver = Driver::new(100, 30);
        let scenario = parse("key Tab\nkey BackTab\nexpect \"TEKS-TIDAK-ADA\"\n").unwrap();

        let report = run(&mut driver, &scenario);

        assert_eq!(report.failures, 1, "log:\n{}", report.log);
        assert_eq!(report.checks, 1, "log:\n{}", report.log);
        assert!(report.log.contains("FAIL baris 3"), "log:\n{}", report.log);
        // The fail-fast log must contain the screen at the moment of failure
        // (the login screen is still up, so its marker is in the dump).
        assert!(
            report.log.contains(" Login "),
            "log harus memuat dump layar saat gagal, log:\n{}",
            report.log
        );
        assert!(
            report.log.contains("5 perintah terakhir yang dieksekusi"),
            "log:\n{}",
            report.log
        );
        assert_eq!(report.summary(), "checks: 1 failures: 1");
    }

    // ── T7a: fake in-test HTTP server ─────────────────────────────────────────
    //
    // A minimal HTTP/1.1 server on 127.0.0.1:0 that records each request line
    // and answers with a fixed JSON body (Content-Length + Connection: close).
    // It lets the DSL tests exercise api_get / expect_json / newest_character
    // against a real (but fake) backend, without touching any real server.

    use std::io::{Read, Write};
    use std::sync::{Arc, Mutex};

    struct FakeServer {
        base: String,
        requests: Arc<Mutex<Vec<String>>>,
    }

    impl FakeServer {
        fn start() -> Self {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind fake server");
            let port = listener.local_addr().expect("fake server addr").port();
            let base = format!("http://127.0.0.1:{port}/api/v1");
            let requests: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
            let reqs = Arc::clone(&requests);
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let Ok(stream) = stream else { continue };
                    let reqs = Arc::clone(&reqs);
                    std::thread::spawn(move || {
                        let mut stream = stream;
                        let _ = handle_fake_conn(&mut stream, &reqs);
                    });
                }
            });
            Self { base, requests }
        }

        fn request_lines(&self) -> Vec<String> {
            self.requests.lock().unwrap().clone()
        }
    }

    /// A full, valid `Character` JSON (so the app's post-login
    /// `fetch_characters` deserializes it). `created_at` differs per character.
    fn character_json(id: &str, name: &str, created: &str) -> String {
        format!(
            r#"{{"id":"{id}","user_id":"33333333-3333-3333-3333-333333333333","name":"{name}","experience_pts":0,"race_id":null,"subrace_id":null,"background_id":null,"class_id":null,"str":10,"dex":10,"con":10,"int":10,"wis":10,"cha":10,"max_hp":10,"current_hp":10,"temp_hp":0,"inspiration":false,"notes":null,"death_saves_successes":0,"death_saves_failures":0,"cp":0,"sp":0,"ep":0,"gp":0,"pp":0,"created_at":"{created}","updated_at":"{created}","languages":null}}"#
        )
    }

    fn characters_list() -> String {
        format!(
            "[{},{}]",
            character_json(
                "11111111-1111-1111-1111-111111111111",
                "Alpha",
                "2026-01-01T00:00:00Z"
            ),
            character_json(
                "22222222-22222222-22222222-222222222222",
                "Beta",
                "2026-06-01T00:00:00Z"
            )
        )
    }

    fn route(path: &str) -> (u16, String) {
        if path == "/api/v1/login" {
            (
                200,
                r#"{"token":"tok-123","user":{"id":"33333333-3333-3333-3333-333333333333","username":"e2e","email":"e2e@example.invalid","created_at":"2026-01-01T00:00:00Z"}}"# .to_string(),
            )
        } else if path == "/api/v1/characters" {
            (200, characters_list())
        } else if path == "/api/v1/whoami" {
            (200, r#"{"name":"test","ok":true,"count":42}"#.to_string())
        } else if path == "/api/v1/missing" {
            (404, r#"{"error":"not found"}"#.to_string())
        } else {
            // compendium endpoints, per-character /classes, etc.
            (200, "[]".to_string())
        }
    }

    fn handle_fake_conn(
        stream: &mut std::net::TcpStream,
        reqs: &Arc<Mutex<Vec<String>>>,
    ) -> std::io::Result<()> {
        let mut all: Vec<u8> = Vec::new();
        let mut buf = [0u8; 4096];
        // Read until the header/body boundary is present.
        loop {
            let text = String::from_utf8_lossy(&all);
            if text.contains("\r\n\r\n") {
                break;
            }
            match stream.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => all.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => continue,
                Err(_) => return Ok(()),
            }
            if all.len() > 1 << 20 {
                break;
            }
        }
        let text = String::from_utf8_lossy(&all).to_string();
        let mut lines = text.lines();
        let request_line = lines.next().unwrap_or("").to_string();
        let mut content_length = 0usize;
        for l in lines {
            let lower = l.to_ascii_lowercase();
            if let Some(v) = lower.strip_prefix("content-length:") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
        // Read the remaining request body (if any).
        let header_end = text.find("\r\n\r\n").map(|i| i + 4).unwrap_or(all.len());
        let mut have_body = all.len().saturating_sub(header_end);
        while have_body < content_length {
            let mut body_buf = [0u8; 1024];
            let n = body_buf.len().min(content_length - have_body);
            match stream.read(&mut body_buf[..n]) {
                Ok(0) => break,
                Ok(n) => have_body += n,
                Err(_) => break,
            }
        }
        reqs.lock().unwrap().push(request_line.clone());

        let path = request_line
            .split_whitespace()
            .nth(1)
            .unwrap_or("")
            .trim_end_matches('/')
            .to_string();
        let (status, body) = route(if path.is_empty() { "/" } else { &path });
        let status_text = if (200..300).contains(&status) {
            "OK"
        } else {
            "Not Found"
        };
        let resp = format!(
            "HTTP/1.1 {status} {status_text}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(resp.as_bytes())?;
        stream.flush()?;
        Ok(())
    }

    /// Log in through the UI (so the app stores a session token) and return
    /// the driver pointed at the fake server.
    fn logged_in_driver(base: String) -> Driver {
        let mut driver = Driver::with_url(100, 30, base);
        driver.type_text("e2e@example.invalid");
        driver.press(KeyCode::Tab, KeyModifiers::NONE);
        driver.type_text("E2ePassw0rd!23");
        driver.press(KeyCode::Enter, KeyModifiers::NONE);
        driver
    }

    #[test]
    fn api_get_success_and_expect_json_passes() {
        let server = FakeServer::start();
        let mut driver = logged_in_driver(server.base.clone());
        let scenario = parse(
            "api_get /whoami\n\
             expect_json /name \"test\"\n\
             expect_json /ok true\n\
             expect_json /count 42\n",
        )
        .unwrap();
        let report = run(&mut driver, &scenario);
        assert_eq!(report.failures, 0, "log:\n{}", report.log);
        assert_eq!(report.checks, 4, "log:\n{}", report.log);
        assert!(
            server
                .request_lines()
                .iter()
                .any(|l| l.contains("/api/v1/whoami"))
        );
    }

    #[test]
    fn expect_json_wrong_value_fails() {
        let server = FakeServer::start();
        let mut driver = logged_in_driver(server.base.clone());
        let scenario = parse("api_get /whoami\nexpect_json /name \"WRONG\"\n").unwrap();
        let report = run(&mut driver, &scenario);
        assert_eq!(report.failures, 1, "log:\n{}", report.log);
        assert!(report.log.contains("FAIL baris 2"), "log:\n{}", report.log);
        assert!(
            report.log.contains("expected \"WRONG\""),
            "log:\n{}",
            report.log
        );
    }

    #[test]
    fn api_get_404_fails_with_status() {
        let server = FakeServer::start();
        let mut driver = logged_in_driver(server.base.clone());
        let scenario = parse("api_get /missing\n").unwrap();
        let report = run(&mut driver, &scenario);
        assert_eq!(report.failures, 1, "log:\n{}", report.log);
        assert!(report.log.contains("status 404"), "log:\n{}", report.log);
    }

    #[test]
    fn newest_character_picks_latest_and_id_in_next_path() {
        let server = FakeServer::start();
        let mut driver = logged_in_driver(server.base.clone());
        let scenario = parse("newest_character\napi_get /characters/{id}/classes\n").unwrap();
        let report = run(&mut driver, &scenario);
        assert_eq!(report.failures, 0, "log:\n{}", report.log);
        assert_eq!(report.checks, 2, "log:\n{}", report.log);
        // {id} must be substituted with the newest character's id (Beta, 2222…).
        assert!(
            server.request_lines().iter().any(|l| l
                .contains("/api/v1/characters/22222222-22222222-22222222-222222222222/classes")),
            "recorded requests: {:?}",
            server.request_lines()
        );
    }

    #[test]
    fn unknown_variable_fails_without_panic() {
        let mut driver = Driver::with_url(100, 30, "http://127.0.0.1:9/api/v1".to_string());
        let scenario = parse("api_get /x/{nope}\n").unwrap();
        let report = run(&mut driver, &scenario);
        assert_eq!(report.failures, 1, "log:\n{}", report.log);
        assert!(
            report.log.contains("unknown variable: {nope}"),
            "log:\n{}",
            report.log
        );
    }

    #[test]
    fn parse_expect_json_invalid_literal_names_the_line() {
        let err = parse("api_get /x\nexpect_json /name notjson\n").unwrap_err();
        assert!(err.contains("baris 2"), "got: {err}");
        assert!(err.contains("bukan JSON valid"), "got: {err}");
    }

    #[test]
    fn parse_expect_json_pointer_without_slash_names_the_line() {
        let err = parse("expect_json name \"x\"\n").unwrap_err();
        assert!(err.contains("baris 1"), "got: {err}");
        assert!(err.contains("harus diawali"), "got: {err}");
    }

    #[test]
    fn parse_styled_commands_and_reject_bad_args() {
        let s = parse(
            "expect_styled \"<hl>a</hl>\"\nexpect_not_styled \"<err>b</err>\"\ndump_styled\n",
        )
        .unwrap();
        assert_eq!(s.commands().len(), 3);
        assert!(parse("dump_styled extra").unwrap_err().contains("baris 1"));
    }

    #[test]
    fn expect_styled_fails_when_plain_text_lacks_style_and_passes_when_styled() {
        let mut d = Driver::new(80, 24);
        let red_scenario = parse("expect_styled \"<hl>Email</hl>\"").unwrap();
        let red_report = run(&mut d, &red_scenario);
        assert_eq!(red_report.failures, 1);
        assert!(red_report.log.contains("layar bergaya saat gagal"));

        let green_scenario =
            parse("expect_styled \"<focus>\"\nexpect_not_styled \"<err>FATAL</err>\"\ndump_styled")
                .unwrap();
        let green_report = run(&mut d, &green_scenario);
        assert_eq!(green_report.failures, 0, "{}", green_report.log);
        assert!(green_report.log.contains("dump_styled (baris 3):"));
    }
}
