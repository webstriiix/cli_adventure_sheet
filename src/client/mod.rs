mod admin;
mod auth;
mod character;
mod compendium;
pub mod image_cache;

use crate::client::image_cache::ImageCache;
use crate::models::ApiErrorResponse;
use image::DynamicImage;

/// The server address compiled in with `API_URL`, if any.
pub const BUILT_IN_BASE_URL: Option<&str> = option_env!("API_URL");

pub const DEFAULT_BASE_URL: &str = match BUILT_IN_BASE_URL {
    Some(url) => url,
    None => "http://localhost:8080/api/v1",
};

/// Without this, a server that is down blocks the screen for minutes.
const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

/// How long a server may take to answer the health check. Free hosting stops
/// an unused server, and the first request then waits about a minute for it.
const WAKE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(90);

/// What the backend answers on `/check_health`.
const HEALTHY: &str = "Server Good";

#[derive(Debug, thiserror::Error)]
pub enum ApiError {
    #[error("Request failed: {0}")]
    Request(#[from] reqwest::Error),

    #[error("API error ({status}): {message}")]
    Api { status: u16, message: String },

    #[error("Parse error: {0}")]
    Parse(String),
}
#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    base_url: String,
    token: Option<String>,
    #[allow(dead_code)] // reserved for future image rendering
    pub image_cache: ImageCache,
}

/// At most `max` bytes of a response body for a log file, cut between
/// characters. `log_body` is false for a body that holds a secret.
fn log_preview(body: &str, max: usize, log_body: bool) -> String {
    if !log_body {
        return format!("(not logged, {} bytes)", body.len());
    }
    if body.len() <= max {
        return body.to_string();
    }
    let cut = body.floor_char_boundary(max);
    format!("{}... ({} bytes total)", &body[..cut], body.len())
}

impl ApiClient {
    #[cfg(test)]
    pub fn new() -> Self {
        Self::for_server(DEFAULT_BASE_URL.to_string())
    }

    /// A client for the server at `base_url`, which includes `/api/v1`.
    pub fn for_server(base_url: String) -> Self {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            base_url,
            token: None,
            image_cache: ImageCache::new(),
        }
    }

    /// A client that talks to `base_url` instead of the compile-time
    /// `API_URL`. Used by the headless driver so a scenario can point at a
    /// scratch backend without rebuilding the binary.
    ///
    /// The request timeout is bounded (5s by default) so a scenario never
    /// hangs forever on an unresponsive backend.
    #[allow(dead_code)] // used by the headless feature
    pub fn with_base_url(base_url: String) -> Self {
        Self::with_base_url_and_timeout(base_url, std::time::Duration::from_secs(5))
    }

    /// Same as [`ApiClient::with_base_url`] but with an explicit request
    /// timeout.
    #[allow(dead_code)] // used by the headless feature
    pub fn with_base_url_and_timeout(base_url: String, timeout: std::time::Duration) -> Self {
        let http = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self {
            http,
            base_url,
            token: None,
            image_cache: ImageCache::new(),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The first of `base_urls` where a backend answers, after redirects.
    /// The error is ready to show to the player.
    pub async fn find_server(base_urls: &[String]) -> Result<String, String> {
        let http = reqwest::Client::builder()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(WAKE_TIMEOUT)
            .build()
            .map_err(|e| e.to_string())?;
        let mut answered = false;
        for base_url in base_urls {
            let Ok(response) = http.get(format!("{base_url}/check_health")).send().await else {
                continue;
            };
            answered = true;
            // A login sent through a redirect would lose its body, so use the
            // address that the redirect leads to.
            let found = response
                .url()
                .as_str()
                .strip_suffix("/check_health")
                .map(str::to_string);
            if response.status().is_success()
                && response.text().await.is_ok_and(|b| b.trim() == HEALTHY)
                && let Some(found) = found
            {
                return Ok(found);
            }
        }
        let shown = crate::utils::server::display(base_urls.last().map_or("", String::as_str));
        Err(if answered {
            format!("{shown} answered, but it is not an Adventure Sheet server.")
        } else {
            format!("Could not reach {shown}. Check the address and that the server is running.")
        })
    }

    pub fn set_token(&mut self, token: String) {
        self.token = Some(token);
    }

    pub fn clear_token(&mut self) {
        self.token = None;
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn auth_get(&self, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.get(self.url(path));
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        req
    }

    fn auth_post(&self, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.post(self.url(path));
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        req
    }

    fn auth_put(&self, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.put(self.url(path));
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        req
    }

    fn auth_delete(&self, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.delete(self.url(path));
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        req
    }

    /// Public authenticated request builders for the submission planner,
    /// which needs arbitrary method + JSON body combinations.
    pub fn raw_post(&self, path: &str) -> reqwest::RequestBuilder {
        self.auth_post(path)
    }
    pub fn raw_patch(&self, path: &str) -> reqwest::RequestBuilder {
        self.auth_patch(path)
    }
    pub fn raw_put(&self, path: &str) -> reqwest::RequestBuilder {
        self.auth_put(path)
    }
    pub fn raw_delete(&self, path: &str) -> reqwest::RequestBuilder {
        self.auth_delete(path)
    }

    fn auth_patch(&self, path: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.patch(self.url(path));
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }
        req
    }

    async fn handle_response<T: serde::de::DeserializeOwned>(
        &self,
        response: reqwest::Response,
    ) -> Result<T, ApiError> {
        self.read_response(response, true).await
    }

    /// Same as [`ApiClient::handle_response`] for responses that carry a
    /// login token: the body never reaches a log file.
    async fn handle_secret_response<T: serde::de::DeserializeOwned>(
        &self,
        response: reqwest::Response,
    ) -> Result<T, ApiError> {
        self.read_response(response, false).await
    }

    async fn read_response<T: serde::de::DeserializeOwned>(
        &self,
        response: reqwest::Response,
        log_body: bool,
    ) -> Result<T, ApiError> {
        let status = response.status();
        let url = response.url().to_string();
        if status.is_success() {
            let body = response.text().await?;
            {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("api_debug.log")
                {
                    let preview = log_preview(&body, 500, log_body);
                    let _ = writeln!(
                        file,
                        "[{}] {} => {}\n",
                        std::any::type_name::<T>(),
                        url,
                        preview
                    );
                }
            }
            match serde_json::from_str::<T>(&body) {
                Ok(data) => Ok(data),
                // The error can quote the body.
                Err(_) if !log_body => Err(ApiError::Parse(
                    "unexpected response from the server".into(),
                )),
                Err(e) => {
                    use std::io::Write;
                    if let Ok(mut file) = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open("deserialize_err.log")
                    {
                        let _ = writeln!(
                            file,
                            "Parse error for type {}: {}\n",
                            std::any::type_name::<T>(),
                            e
                        );
                    }
                    Err(ApiError::Parse(e.to_string()))
                }
            }
        } else {
            // Read body text for diagnostics and log it.
            let body_text = response.text().await.unwrap_or_default();
            // Log to api_error.log for debugging server validation errors
            {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("api_error.log")
                {
                    let preview = log_preview(&body_text, 1000, log_body);
                    let _ = writeln!(file, "[{}] HTTP {} => {}\n", url, status.as_u16(), preview);
                }
            }

            let message = match serde_json::from_str::<ApiErrorResponse>(&body_text) {
                Ok(err) => err.error,
                Err(_) => format!("HTTP {}: {}", status.as_u16(), body_text),
            };
            Err(ApiError::Api {
                status: status.as_u16(),
                message,
            })
        }
    }

    async fn handle_empty_response(&self, response: reqwest::Response) -> Result<(), ApiError> {
        let status = response.status();
        let url = response.url().to_string();
        if status.is_success() {
            Ok(())
        } else {
            // Read body text and log for diagnostics
            let body_text = response.text().await.unwrap_or_default();
            {
                use std::io::Write;
                if let Ok(mut file) = std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open("api_error.log")
                {
                    let preview = log_preview(&body_text, 1000, true);
                    let _ = writeln!(file, "[{}] HTTP {} => {}\n", url, status.as_u16(), preview);
                }
            }
            let message = match serde_json::from_str::<ApiErrorResponse>(&body_text) {
                Ok(err) => err.error,
                Err(_) => format!("HTTP {}: {}", status.as_u16(), body_text),
            };
            Err(ApiError::Api {
                status: status.as_u16(),
                message,
            })
        }
    }

    #[allow(dead_code)] // reserved for future image rendering
    pub async fn fetch_image(&self, image_path: &str) -> Result<DynamicImage, ApiError> {
        // Image endpoint uses server root (e.g., http://localhost:3000/images/...) rather than /api/v1
        let url = format!(
            "http://localhost:3000/images/{}",
            image_path.trim_start_matches('/')
        );
        let response = self.http.get(&url).send().await?;
        let bytes = response.bytes().await?;
        let img = image::load_from_memory(&bytes).map_err(|e| ApiError::Parse(e.to_string()))?;
        Ok(img)
    }

    pub async fn check_health(&self) -> bool {
        let url = self.url("/check_health");
        match self.http.get(&url).send().await {
            Ok(resp) => resp.status().is_success(),
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_preview_cuts_between_characters() {
        let body = format!("{}é tail", "a".repeat(499));
        let preview = log_preview(&body, 500, true);
        assert!(preview.starts_with(&"a".repeat(499)));
        assert!(!preview.contains('é'));
        assert_eq!(log_preview("short", 500, true), "short");
    }

    #[test]
    fn log_preview_leaves_secrets_out() {
        assert!(!log_preview(r#"{"token":"abc"}"#, 500, false).contains("abc"));
    }
}
