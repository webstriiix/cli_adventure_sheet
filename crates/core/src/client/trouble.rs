//! Answers that come from the host of the server, not from the backend.
//!
//! Free hosting stops an unused server. While it is stopped, the host answers
//! apps with a page that only a browser can pass, and that visit starts the
//! server. The app never tries to pass it: it asks the player to open the page.

use reqwest::header::HeaderMap;

/// Longest text of an unknown answer to show.
const MAX_SHOWN: usize = 200;

/// Why the server cannot be used right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Trouble {
    #[error("the server is asleep")]
    Asleep,
    /// The host found no running backend.
    #[error("the server is not running (HTTP {0})")]
    Down(u16),
}

impl Trouble {
    /// Read an answer that is not a success.
    pub(crate) fn of(status: u16, headers: &HeaderMap, body: &str) -> Option<Self> {
        // The backend answers errors in JSON.
        if serde_json::from_str::<serde_json::Value>(body).is_ok() {
            return None;
        }
        let challenge = headers
            .get("cf-mitigated")
            .is_some_and(|value| value == "challenge")
            || body.contains("challenges.cloudflare.com");
        match status {
            _ if challenge => Some(Self::Asleep),
            429 if is_web_page(body) => Some(Self::Asleep),
            502..=504 => Some(Self::Down(status)),
            _ => None,
        }
    }
}

/// Why [`find_server`](super::ApiClient::find_server) found none. The text is
/// ready to show to the player.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotFound {
    #[error("Not connected: {trouble}.")]
    Unavailable { base_url: String, trouble: Trouble },
    #[error("{0}")]
    Other(String),
}

fn is_web_page(body: &str) -> bool {
    let start = body.trim_start().get(..14).unwrap_or(body.trim_start());
    let start = start.to_ascii_lowercase();
    start.starts_with("<!doctype html") || start.starts_with("<html")
}

/// The text of an unknown answer, for one line on the screen.
pub(crate) fn short_text(body: &str) -> String {
    let body = body.trim();
    if body.is_empty() {
        return "no explanation from the server".into();
    }
    if is_web_page(body) {
        return "the server sent a web page instead of data".into();
    }
    let line = body.lines().next().unwrap_or_default();
    match line.char_indices().nth(MAX_SHOWN) {
        Some((cut, _)) => format!("{}…", &line[..cut]),
        None => line.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CHALLENGE: &str = r#"<!DOCTYPE html><html><head><meta content="script-src https://challenges.cloudflare.com"></head></html>"#;

    #[test]
    fn tells_a_host_from_the_backend() {
        let none = HeaderMap::new();
        let of = |status, body| Trouble::of(status, &none, body);
        assert_eq!(of(429, CHALLENGE), Some(Trouble::Asleep));
        assert_eq!(of(403, CHALLENGE), Some(Trouble::Asleep));
        assert_eq!(of(429, "<html>wait</html>"), Some(Trouble::Asleep));
        assert_eq!(of(502, ""), Some(Trouble::Down(502)));
        assert_eq!(of(503, "<html></html>"), Some(Trouble::Down(503)));

        assert_eq!(of(429, r#"{"error":"Too many logins"}"#), None);
        assert_eq!(of(503, r#"{"error":"No database"}"#), None);
        assert_eq!(of(404, "<html></html>"), None);

        let mut mitigated = HeaderMap::new();
        mitigated.insert("cf-mitigated", "challenge".parse().unwrap());
        assert_eq!(Trouble::of(403, &mitigated, ""), Some(Trouble::Asleep));
    }

    #[test]
    fn never_shows_a_web_page() {
        assert!(!short_text("\n<!DOCTYPE html><p>x").contains('<'));
        assert!(!short_text("<HTML><p>x").contains('<'));
        assert_eq!(short_text("Not here\nmore"), "Not here");
        assert_eq!(short_text(&"é".repeat(300)).chars().count(), 201);
        assert_eq!(short_text("é"), "é");
    }
}
