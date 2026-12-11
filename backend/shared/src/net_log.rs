//! Logging of network requests.
//!
//! Every HTTP request of the server goes through [`execute`] (or one of its
//! forms: [`SendLogged`], [`ExecuteLogged`] and their blocking twins), so all
//! of them are logged the same way:
//!
//! * Normally only failures: a request that got no answer, or an answer with
//!   status 400 or above, with the headers sent and received and the start of
//!   the answer. The same failure of the same server is described in full
//!   at most once per [`REPEAT_WINDOW`].
//! * In the debug mode every request and answer, with headers and the start
//!   of every text answer.
//!
//! Secrets never reach the log: cookies, authorization headers, tokens in
//! the URL or in a JSON answer are replaced by `<hidden ...>`, and answers to
//! requests that carry credentials are not shown at all. Images are never
//! shown, only their type and size.
//!
//! The headers shown are the ones of the request itself; default headers of
//! the client (e.g. its user agent) are added by the client later.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use once_cell::sync::Lazy;
use regex::Regex;
use reqwest::header::HeaderMap;
use reqwest::ResponseBuilderExt;
use reqwest::{Method, StatusCode};
use url::Url;

use crate::log_context;

/// How long a failure of a server is not described in full again.
pub const REPEAT_WINDOW: Duration = Duration::from_secs(600);
/// Characters of an answer shown for a failure.
const PREVIEW_CHARS: usize = 300;
/// Characters of an answer shown in the debug mode.
const DEBUG_PREVIEW_CHARS: usize = 1000;
/// Answers larger than this are not read for the log.
const MAX_PREVIEW_BODY: u64 = 4 * 1024 * 1024;

static LAST_DESCRIBED: Lazy<Mutex<HashMap<(String, u16), Instant>>> =
    Lazy::new(|| Mutex::new(HashMap::new()));

static SECRET_JSON_FIELD: Lazy<Regex> = Lazy::new(|| {
    Regex::new(
        r#"(?i)"([a-z0-9_\-]*(?:token|secret|password|passwd|session|api_?key|auth)[a-z0-9_\-]*)"\s*:\s*"[^"]*""#,
    )
    .unwrap()
});

/// Sends a request built with a `reqwest::RequestBuilder`, logging it.
pub trait SendLogged {
    fn send_logged(
        self,
    ) -> impl std::future::Future<Output = reqwest::Result<reqwest::Response>> + Send;
}

impl SendLogged for reqwest::RequestBuilder {
    fn send_logged(
        self,
    ) -> impl std::future::Future<Output = reqwest::Result<reqwest::Response>> + Send {
        let (client, request) = self.build_split();
        async move { execute(&client, request?).await }
    }
}

/// Executes a `reqwest::Request`, logging it.
pub trait ExecuteLogged {
    fn execute_logged(
        &self,
        request: reqwest::Request,
    ) -> impl std::future::Future<Output = reqwest::Result<reqwest::Response>> + Send;
}

impl ExecuteLogged for reqwest::Client {
    fn execute_logged(
        &self,
        request: reqwest::Request,
    ) -> impl std::future::Future<Output = reqwest::Result<reqwest::Response>> + Send {
        execute(self, request)
    }
}

/// [`SendLogged`] for the blocking client.
pub trait SendLoggedBlocking {
    fn send_logged(self) -> reqwest::Result<reqwest::blocking::Response>;
}

impl SendLoggedBlocking for reqwest::blocking::RequestBuilder {
    fn send_logged(self) -> reqwest::Result<reqwest::blocking::Response> {
        let (client, request) = self.build_split();
        execute_blocking(&client, request?)
    }
}

/// [`ExecuteLogged`] for the blocking client.
pub trait ExecuteLoggedBlocking {
    fn execute_logged(
        &self,
        request: reqwest::blocking::Request,
    ) -> reqwest::Result<reqwest::blocking::Response>;
}

impl ExecuteLoggedBlocking for reqwest::blocking::Client {
    fn execute_logged(
        &self,
        request: reqwest::blocking::Request,
    ) -> reqwest::Result<reqwest::blocking::Response> {
        execute_blocking(self, request)
    }
}

/// What was sent, kept for the log line written after the answer.
pub struct Sent {
    method: Method,
    url: Url,
    headers: Vec<(String, String)>,
    started: Instant,
}

impl Sent {
    /// Notes a request that is about to be sent.
    pub fn new<'a>(
        method: &Method,
        url: &Url,
        headers: impl IntoIterator<Item = (&'a str, &'a [u8])>,
    ) -> Self {
        let sent = Self {
            method: method.clone(),
            url: url.clone(),
            headers: headers
                .into_iter()
                .map(|(name, value)| {
                    (
                        name.to_string(),
                        String::from_utf8_lossy(value).into_owned(),
                    )
                })
                .collect(),
            started: Instant::now(),
        };
        if log_context::debug() {
            log::debug!(
                "net -> {} {} headers: {}",
                sent.method,
                hide_url_secrets(&sent.url),
                format_headers(sent.headers.iter().map(|(n, v)| (n.as_str(), v.as_str())))
            );
        }
        sent
    }

    fn from_header_map(method: &Method, url: &Url, headers: &HeaderMap) -> Self {
        Self::new(
            method,
            url,
            headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_bytes())),
        )
    }

    fn host(&self) -> String {
        self.url.host_str().unwrap_or("?").to_string()
    }

    /// Whether the answer is to be read to show its start.
    pub fn wants_body(&self, status: StatusCode, headers: &HeaderMap) -> bool {
        if !self.may_show_body() || !is_text(headers) || too_large(headers) {
            return false;
        }
        log_context::debug() || (status.as_u16() >= 400 && self.first_in_window(status))
    }

    fn may_show_body(&self) -> bool {
        let carries_credentials = self.headers.iter().any(|(name, _)| {
            let name = name.to_ascii_lowercase();
            name == "authorization" || name == "proxy-authorization"
        });
        let path = self.url.path().to_ascii_lowercase();
        !carries_credentials && !path.contains("token") && !path.contains("oauth")
    }

    fn first_in_window(&self, status: StatusCode) -> bool {
        let key = (self.host(), status.as_u16());
        let mut last = LAST_DESCRIBED.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        match last.get(&key) {
            Some(time) if now.duration_since(*time) < REPEAT_WINDOW => false,
            _ => {
                last.insert(key, now);
                true
            }
        }
    }

    /// Logs the answer. `body` is the answer read by [`Self::wants_body`].
    pub fn answered(&self, status: StatusCode, headers: &HeaderMap, body: Option<&[u8]>) {
        let elapsed = self.started.elapsed();
        log_context::record_step(format!("net {}", self.host()), elapsed);

        let failed = status.as_u16() >= 400;
        let debug = log_context::debug();
        // A failure is described in full once per window; `wants_body`
        // took the decision for text answers already.
        let describe = debug
            || (failed
                && if is_text(headers) && self.may_show_body() && !too_large(headers) {
                    body.is_some()
                } else {
                    self.first_in_window(status)
                });
        if !describe {
            return;
        }

        let answer = match body {
            Some(body) => preview(
                body,
                if debug {
                    DEBUG_PREVIEW_CHARS
                } else {
                    PREVIEW_CHARS
                },
            ),
            None => describe_unread_body(headers, self.may_show_body()),
        };
        let line = format!(
            "net <- {} {} {} in {} ms; sent: {}; received: {}; answer: {answer}",
            status.as_u16(),
            self.method,
            hide_url_secrets(&self.url),
            elapsed.as_millis(),
            format_headers(self.headers.iter().map(|(n, v)| (n.as_str(), v.as_str()))),
            format_headers(
                headers
                    .iter()
                    .map(|(n, v)| (n.as_str(), v.to_str().unwrap_or("<binary>")))
            ),
        );
        if failed {
            log::warn!("{line}");
        } else {
            log::debug!("{line}");
        }
    }

    /// Logs a request that got no answer.
    pub fn failed(&self, error: &dyn std::fmt::Display) {
        let elapsed = self.started.elapsed();
        log_context::record_step(format!("net {} (failed)", self.host()), elapsed);
        log::warn!(
            "net <- no answer {} {} after {} ms: {error}; sent: {}",
            self.method,
            hide_url_secrets(&self.url),
            elapsed.as_millis(),
            format_headers(self.headers.iter().map(|(n, v)| (n.as_str(), v.as_str())))
        );
    }
}

/// `reqwest::Client::execute` with logging.
pub async fn execute(
    client: &reqwest::Client,
    request: reqwest::Request,
) -> reqwest::Result<reqwest::Response> {
    let sent = Sent::from_header_map(request.method(), request.url(), request.headers());
    let response = match client.execute(request).await {
        Ok(response) => response,
        Err(error) => {
            sent.failed(&error);
            return Err(error);
        }
    };

    let status = response.status();
    if !sent.wants_body(status, response.headers()) {
        sent.answered(status, response.headers(), None);
        return Ok(response);
    }

    let version = response.version();
    let headers = response.headers().clone();
    let url = response.url().clone();
    let body = match response.bytes().await {
        Ok(body) => body,
        Err(error) => {
            sent.failed(&error);
            return Err(error);
        }
    };
    sent.answered(status, &headers, Some(&body));
    Ok(rebuild(status, version, url, headers, body).into())
}

/// `reqwest::blocking::Client::execute` with logging.
pub fn execute_blocking(
    client: &reqwest::blocking::Client,
    request: reqwest::blocking::Request,
) -> reqwest::Result<reqwest::blocking::Response> {
    let sent = Sent::from_header_map(request.method(), request.url(), request.headers());
    let response = match client.execute(request) {
        Ok(response) => response,
        Err(error) => {
            sent.failed(&error);
            return Err(error);
        }
    };

    let status = response.status();
    if !sent.wants_body(status, response.headers()) {
        sent.answered(status, response.headers(), None);
        return Ok(response);
    }

    let version = response.version();
    let headers = response.headers().clone();
    let url = response.url().clone();
    let body = match response.bytes() {
        Ok(body) => body,
        Err(error) => {
            sent.failed(&error);
            return Err(error);
        }
    };
    sent.answered(status, &headers, Some(&body));
    Ok(rebuild(status, version, url, headers, body).into())
}

/// An answer whose body was read for the log, put together again for the
/// caller.
fn rebuild(
    status: StatusCode,
    version: reqwest::Version,
    url: Url,
    headers: HeaderMap,
    body: bytes::Bytes,
) -> http::Response<bytes::Bytes> {
    let mut response = http::Response::builder()
        .status(status)
        .version(version)
        .url(url)
        .body(body)
        .expect("status and version come from a valid response");
    *response.headers_mut() = headers;
    response
}

fn content_type(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
}

fn is_text(headers: &HeaderMap) -> bool {
    match content_type(headers) {
        None => true,
        Some(content_type) => {
            let content_type = content_type.to_ascii_lowercase();
            [
                "text",
                "json",
                "xml",
                "javascript",
                "html",
                "x-www-form-urlencoded",
            ]
            .iter()
            .any(|kind| content_type.contains(kind))
        }
    }
}

fn too_large(headers: &HeaderMap) -> bool {
    headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok())
        .is_some_and(|length| length > MAX_PREVIEW_BODY)
}

fn describe_unread_body(headers: &HeaderMap, may_show: bool) -> String {
    let length = headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .map(|length| format!("{length} bytes"))
        .unwrap_or_else(|| "size unknown".to_string());
    let content_type = content_type(headers).unwrap_or("no type");
    if may_show {
        format!("not shown ({content_type}, {length})")
    } else {
        format!("hidden, the request carries credentials ({content_type}, {length})")
    }
}

/// The start of an answer, on one line, with secret JSON fields hidden.
pub fn preview(body: &[u8], chars: usize) -> String {
    let text = String::from_utf8_lossy(body);
    let one_line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let hidden = SECRET_JSON_FIELD.replace_all(&one_line, r#""$1":"<hidden>""#);
    let total = hidden.chars().count();
    let mut shown: String = hidden.chars().take(chars).collect();
    if total > chars {
        shown.push_str(&format!("... ({} bytes)", body.len()));
    }
    format!("\"{shown}\"")
}

fn is_secret_header(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    matches!(
        name.as_str(),
        "cookie" | "set-cookie" | "authorization" | "proxy-authorization"
    ) || [
        "token", "secret", "session", "api-key", "apikey", "auth", "password",
    ]
    .iter()
    .any(|part| name.contains(part))
}

/// Headers as `name: value` pairs with secret values hidden.
pub fn format_headers<'a>(headers: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let shown: Vec<String> = headers
        .map(|(name, value)| {
            if is_secret_header(name) {
                format!("{name}: <hidden, {} chars>", value.len())
            } else {
                format!("{name}: {value}")
            }
        })
        .collect();
    if shown.is_empty() {
        "none".to_string()
    } else {
        format!("[{}]", shown.join(", "))
    }
}

fn is_secret_query_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    [
        "token", "secret", "key", "code", "password", "auth", "sig", "session",
    ]
    .iter()
    .any(|part| name.contains(part))
}

/// The URL with the values of secret query parameters hidden.
pub fn hide_url_secrets(url: &Url) -> String {
    if url.query().is_none()
        || !url
            .query_pairs()
            .any(|(name, _)| is_secret_query_name(&name))
    {
        return url.to_string();
    }
    let mut shown = url.clone();
    let pairs: Vec<(String, String)> = url
        .query_pairs()
        .map(|(name, value)| {
            let value = if is_secret_query_name(&name) {
                "<hidden>".to_string()
            } else {
                value.into_owned()
            };
            (name.into_owned(), value)
        })
        .collect();
    shown.query_pairs_mut().clear().extend_pairs(pairs);
    shown.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_hidden() {
        let headers = format_headers(
            [
                ("Referer", "https://example.com/"),
                ("Cookie", "cf_clearance=abc"),
                ("Authorization", "Bearer xyz"),
                ("X-Api-Key", "k"),
            ]
            .into_iter(),
        );
        assert_eq!(
            headers,
            "[Referer: https://example.com/, Cookie: <hidden, 16 chars>, \
             Authorization: <hidden, 10 chars>, X-Api-Key: <hidden, 1 chars>]"
        );

        let url = Url::parse("https://example.com/search?q=neko&access_token=abc&page=2").unwrap();
        assert_eq!(
            hide_url_secrets(&url),
            "https://example.com/search?q=neko&access_token=%3Chidden%3E&page=2"
        );
        let plain = Url::parse("https://example.com/search?q=neko").unwrap();
        assert_eq!(
            hide_url_secrets(&plain),
            "https://example.com/search?q=neko"
        );

        assert_eq!(
            preview(br#"{"access_token": "abc", "expires_in": 3600}"#, 300),
            r#""{"access_token":"<hidden>", "expires_in": 3600}""#
        );
    }

    #[test]
    fn previews_are_one_line_and_cut() {
        assert_eq!(
            preview(b"<html>\n  <title>Just a moment...</title>\n</html>", 20),
            "\"<html> <title>Just a... (48 bytes)\""
        );
    }

    #[test]
    fn requests_with_credentials_never_show_the_answer() {
        let url = Url::parse("https://api.myanimelist.net/v2/users/@me").unwrap();
        let sent = Sent::new(
            &Method::GET,
            &url,
            [("authorization", b"Bearer x".as_slice())],
        );
        assert!(!sent.wants_body(StatusCode::UNAUTHORIZED, &HeaderMap::new()));

        let token_url = Url::parse("https://myanimelist.net/v1/oauth2/token").unwrap();
        let sent = Sent::new(&Method::POST, &token_url, []);
        assert!(!sent.wants_body(StatusCode::BAD_REQUEST, &HeaderMap::new()));
    }

    #[test]
    fn a_failure_is_described_once_per_window() {
        let url = Url::parse("https://once-per-window.test/cover.jpg").unwrap();
        let sent = Sent::new(&Method::GET, &url, []);
        assert!(sent.wants_body(StatusCode::FORBIDDEN, &HeaderMap::new()));
        assert!(!sent.wants_body(StatusCode::FORBIDDEN, &HeaderMap::new()));
        assert!(sent.wants_body(StatusCode::NOT_FOUND, &HeaderMap::new()));
        assert!(!sent.wants_body(StatusCode::OK, &HeaderMap::new()));
    }
}
