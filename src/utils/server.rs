//! Server addresses: reading what the player typed, and keeping each
//! server's local data apart.

use reqwest::Url;
use std::net::IpAddr;

/// Every backend serves its API under this path.
const API_PATH: &str = "/api/v1";
const MAX_LEN: usize = 200;

/// Read a typed server address into the base URLs worth trying, best first.
///
/// The scheme and `/api/v1` may be left out. A missing scheme means `https`,
/// except for this computer and private network addresses, which rarely have a
/// certificate.
pub fn candidates(input: &str) -> Result<Vec<String>, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("Type the address of your server.".into());
    }
    if input.len() > MAX_LEN {
        return Err("That address is too long.".into());
    }

    let url = match input.split_once("://") {
        Some((scheme, _)) => {
            let scheme = scheme.to_ascii_lowercase();
            if scheme.starts_with("postgres") {
                return Err(
                    "That is a database address. Type the address of the backend \
                            instead; the database password stays on the server."
                        .into(),
                );
            }
            if scheme != "http" && scheme != "https" {
                return Err("The address must start with https:// or http://.".into());
            }
            Url::parse(input)
        }
        None => Url::parse(&format!("http://{input}")).and_then(|url| {
            if is_local(&url) {
                Ok(url)
            } else {
                Url::parse(&format!("https://{input}"))
            }
        }),
    }
    .map_err(|_| "That is not a valid address. Example: https://dnd.example.com".to_string())?;

    if !url.username().is_empty() || url.password().is_some() {
        return Err(
            "Leave the username and password out of the address. You log in on the next screen."
                .into(),
        );
    }
    if url.query().is_some() || url.fragment().is_some() {
        return Err("Leave out everything from ? or # in the address.".into());
    }

    let origin = url.origin().ascii_serialization();
    let path = url.path().trim_end_matches('/');
    Ok(if path.is_empty() {
        vec![format!("{origin}{API_PATH}")]
    } else if path.ends_with(API_PATH) {
        vec![format!("{origin}{path}")]
    } else {
        vec![
            format!("{origin}{path}"),
            format!("{origin}{path}{API_PATH}"),
        ]
    })
}

/// The base URL for an address that is used without checking it first.
pub fn normalize(input: &str) -> Result<String, String> {
    Ok(candidates(input)?.swap_remove(0))
}

/// The address as shown to the player: without the API path.
pub fn display(base_url: &str) -> &str {
    base_url.strip_suffix(API_PATH).unwrap_or(base_url)
}

/// `true` when a password sent to this address could be read on the way.
pub fn is_unencrypted(base_url: &str) -> bool {
    Url::parse(base_url).is_ok_and(|url| url.scheme() == "http" && !is_loopback(&url))
}

/// Folder name for the data of one server. Two different addresses never
/// share a name, also on a file system that ignores case.
pub fn storage_key(base_url: &str) -> String {
    let mut key = String::with_capacity(base_url.len());
    for byte in base_url.bytes() {
        match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' => key.push(char::from(byte)),
            _ => key.push_str(&format!("_{byte:02x}")),
        }
    }
    key
}

fn host_ip(url: &Url) -> Option<IpAddr> {
    url.host_str()?
        .trim_matches(|c| c == '[' || c == ']')
        .parse()
        .ok()
}

fn is_loopback(url: &Url) -> bool {
    match host_ip(url) {
        Some(ip) => ip.is_loopback(),
        None => url
            .host_str()
            .is_some_and(|host| host == "localhost" || host.ends_with(".localhost")),
    }
}

fn is_local(url: &Url) -> bool {
    is_loopback(url)
        || matches!(host_ip(url), Some(IpAddr::V4(ip)) if ip.is_private() || ip.is_link_local())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_in_scheme_and_api_path() {
        for (typed, expected) in [
            ("dnd.example.com", "https://dnd.example.com/api/v1"),
            (
                " https://DND.example.com/ ",
                "https://dnd.example.com/api/v1",
            ),
            (
                "https://dnd.example.com:443/api/v1/",
                "https://dnd.example.com/api/v1",
            ),
            ("http://dnd.example.com", "http://dnd.example.com/api/v1"),
            ("localhost:8080", "http://localhost:8080/api/v1"),
            ("127.0.0.1:9", "http://127.0.0.1:9/api/v1"),
            ("[::1]:8080", "http://[::1]:8080/api/v1"),
            ("192.168.1.5:8080", "http://192.168.1.5:8080/api/v1"),
            ("8.8.8.8", "https://8.8.8.8/api/v1"),
        ] {
            assert_eq!(
                candidates(typed).unwrap(),
                vec![expected],
                "typed {typed:?}"
            );
        }
        assert_eq!(
            candidates("example.com/dnd").unwrap(),
            vec!["https://example.com/dnd", "https://example.com/dnd/api/v1"]
        );
    }

    #[test]
    fn rejects_what_is_not_a_server_address() {
        for typed in [
            "",
            "   ",
            "ftp://example.com",
            "https://",
            "two words",
            "https://example.com/?a=1",
            "me:secret@example.com",
        ] {
            assert!(candidates(typed).is_err(), "typed {typed:?}");
        }
        let error = candidates("postgres://user:hunter2@db.example.com/dnd").unwrap_err();
        assert!(error.contains("database"));
        assert!(!error.contains("hunter2"));
    }

    #[test]
    fn storage_keys_do_not_collide() {
        let urls = [
            "https://a-b.com/api/v1",
            "https://a.b.com/api/v1",
            "http://a-b.com/api/v1",
            "https://a-b.com:8443/api/v1",
            "https://a-b.com/X/api/v1",
            "https://a-b.com/x/api/v1",
            "https://a-b.com/_78/api/v1",
        ];
        let keys: std::collections::HashSet<_> = urls
            .iter()
            .map(|url| storage_key(url).to_lowercase())
            .collect();
        assert_eq!(keys.len(), urls.len());
        assert!(keys.iter().all(|key| !key.contains('/')));
    }

    #[test]
    fn only_remote_http_counts_as_unencrypted() {
        assert!(is_unencrypted("http://dnd.example.com/api/v1"));
        assert!(is_unencrypted("http://192.168.1.5:8080/api/v1"));
        assert!(!is_unencrypted("http://localhost:8080/api/v1"));
        assert!(!is_unencrypted("http://[::1]:8080/api/v1"));
        assert!(!is_unencrypted("https://dnd.example.com/api/v1"));
    }
}
