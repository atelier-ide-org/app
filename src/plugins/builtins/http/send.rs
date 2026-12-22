//! Sends a request of an `.http` file, in a thread of its own, and makes its response readable.

use super::parse::{Body, Request, Variables};
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

/// A response is read up to this size; the rest is left.
const MAX_BODY: u64 = 50 * 1024 * 1024;
pub const TIMEOUT: Duration = Duration::from_secs(60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);

/// A request ready to go: its variables filled, its body read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Prepared {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
}

impl Prepared {
    /// The request as it was sent, for the history.
    pub fn text(&self) -> String {
        let mut text = format!("{} {}\n", self.method, self.url);
        for (name, value) in &self.headers {
            text.push_str(&format!("{name}: {value}\n"));
        }
        if let Some(body) = &self.body {
            text.push('\n');
            text.push_str(&String::from_utf8_lossy(body));
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub reason: String,
    pub version: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The body was longer than what was read.
    pub truncated: bool,
    pub elapsed: Duration,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }

    pub fn content_type(&self) -> &str {
        self.header("content-type").unwrap_or_default()
    }

    /// The body to read: JSON indented, text as it is, binary data as its size.
    pub fn pretty_body(&self) -> String {
        pretty_body(self.content_type(), &self.body)
    }
}

pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Fills the variables of a request and reads its body. The file of a body (`< ./x.json`) is
/// read next to `dir`, the folder of the `.http` file. An unknown variable is an error: it would
/// go out as `{{name}}`.
pub fn prepare(request: &Request, variables: &Variables, dir: &Path) -> Result<Prepared, String> {
    let mut unknown: Vec<String> = Vec::new();
    let mut fill = |text: &str| {
        let (filled, missing) = variables.substitute(text);
        for name in missing {
            if !unknown.contains(&name) {
                unknown.push(name);
            }
        }
        filled
    };
    let url = fill(&request.url);
    let headers: Vec<(String, String)> = (request.headers.iter())
        .map(|(name, value)| (fill(name), fill(value)))
        .collect();
    let body = match &request.body {
        Body::None => None,
        Body::Text(text) => Some(fill(text).into_bytes()),
        Body::File { path, substitute } => {
            let path = fill(path);
            let file = dir.join(&path);
            let bytes = std::fs::read(&file)
                .map_err(|e| trf!("http.body_file_unreadable", file = path, error = e))?;
            match substitute {
                true => Some(fill(&String::from_utf8_lossy(&bytes)).into_bytes()),
                false => Some(bytes),
            }
        }
    };
    if !unknown.is_empty() {
        return Err(trf!("http.unknown_variables", names = unknown.join(", ")));
    }
    let url = absolute_url(url.trim(), &headers)?;
    Ok(Prepared {
        method: request.method.clone(),
        url,
        headers,
        body,
    })
}

/// The address to call: `http://` added when no scheme is written, and the `Host` header put
/// in front of a path (`GET /users` with `Host: example.com`).
pub fn absolute_url(url: &str, headers: &[(String, String)]) -> Result<String, String> {
    if url.is_empty() {
        return Err(tr!("http.no_url").into());
    }
    if url.contains("://") {
        return Ok(url.to_string());
    }
    if url.starts_with('/') {
        return match header(headers, "host") {
            Some(host) => Ok(format!("http://{}{url}", host.trim())),
            None => Err(trf!("http.relative_url", url = url)),
        };
    }
    Ok(format!("http://{url}"))
}

/// Sends a request and reads all of its response. Never panics: what goes wrong is a message.
pub fn send(prepared: &Prepared) -> Result<Response, String> {
    use ureq::http;
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .allow_non_standard_methods(true)
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .user_agent("Atelier-HTTP-Client")
        .build()
        .into();
    let method = http::Method::from_bytes(prepared.method.as_bytes())
        .map_err(|_| trf!("http.bad_method", method = prepared.method))?;
    let mut builder = http::Request::builder()
        .method(method)
        .uri(prepared.url.as_str());
    for (name, value) in &prepared.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }
    let started = Instant::now();
    // No body at all, rather than an empty one: a GET goes without `Content-Length: 0`.
    let sent = match prepared.body.clone() {
        Some(body) => builder.body(body).map(|r| agent.run(r)),
        None => builder.body(ureq::SendBody::none()).map(|r| agent.run(r)),
    };
    let mut response = sent
        .map_err(|e| describe_http(&e))?
        .map_err(|e| describe(&e, &prepared.url))?;
    let status = response.status();
    let version = format!("{:?}", response.version());
    let headers: Vec<(String, String)> = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                String::from_utf8_lossy(value.as_bytes()).into_owned(),
            )
        })
        .collect();
    let mut reader = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY + 1)
        .reader();
    let mut body = Vec::new();
    let mut chunk = vec![0; 64 * 1024];
    let mut truncated = false;
    loop {
        match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => {
                body.extend_from_slice(&chunk[..n]);
                if body.len() as u64 > MAX_BODY {
                    body.truncate(MAX_BODY as usize);
                    truncated = true;
                    break;
                }
            }
            Err(error) => {
                if body.is_empty() {
                    return Err(trf!("http.read_failed", error = error));
                }
                truncated = true;
                break;
            }
        }
    }
    Ok(Response {
        status: status.as_u16(),
        reason: status.canonical_reason().unwrap_or_default().to_string(),
        version,
        headers,
        body,
        truncated,
        elapsed: started.elapsed(),
    })
}

fn describe_http(error: &ureq::http::Error) -> String {
    trf!("http.bad_request", error = error)
}

/// A clean message for what kept a request from getting an answer.
fn describe(error: &ureq::Error, url: &str) -> String {
    let host = ureq::http::Uri::try_from(url)
        .ok()
        .and_then(|u| u.host().map(str::to_string))
        .unwrap_or_else(|| url.to_string());
    match error {
        ureq::Error::HostNotFound => trf!("http.host_not_found", host = host),
        ureq::Error::Timeout(_) => trf!("http.timed_out", seconds = TIMEOUT.as_secs()),
        ureq::Error::ConnectionFailed => trf!("http.connection_failed", host = host),
        ureq::Error::Tls(reason) => trf!("http.tls_failed", error = reason),
        ureq::Error::BadUri(reason) => trf!("http.bad_url", error = reason),
        ureq::Error::TooManyRedirects => tr!("http.too_many_redirects").into(),
        ureq::Error::Io(io) => match io.kind() {
            std::io::ErrorKind::ConnectionRefused => trf!("http.connection_refused", host = host),
            std::io::ErrorKind::TimedOut => {
                trf!("http.timed_out", seconds = TIMEOUT.as_secs())
            }
            _ => io.to_string(),
        },
        other => other.to_string(),
    }
}

/// The body of a response to read: JSON indented, text as it is, binary data as its size.
pub fn pretty_body(content_type: &str, body: &[u8]) -> String {
    if body.is_empty() {
        return String::new();
    }
    let json = content_type.contains("json")
        || matches!(
            body.iter().find(|b| !b.is_ascii_whitespace()),
            Some(b'{' | b'[')
        );
    if json
        && let Ok(value) = serde_json::from_slice::<serde_json::Value>(body)
        && let Ok(text) = serde_json::to_string_pretty(&value)
    {
        return text;
    }
    if is_binary(body) {
        return trf!("http.binary_body", size = human_size(body.len() as u64));
    }
    String::from_utf8_lossy(body).into_owned()
}

/// Data that is not text: a NUL among its first bytes.
pub fn is_binary(body: &[u8]) -> bool {
    body.iter().take(8000).any(|&b| b == 0)
}

/// `512 B`, `1.5 KB`, `2.0 MB`.
pub fn human_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    let size = bytes as f64;
    if size < KB {
        format!("{bytes} B")
    } else if size < KB * KB {
        format!("{:.1} KB", size / KB)
    } else {
        format!("{:.1} MB", size / KB / KB)
    }
}

/// `120 ms`, `1.25 s`.
pub fn human_time(time: Duration) -> String {
    let ms = time.as_millis();
    if ms < 1000 {
        format!("{ms} ms")
    } else {
        format!("{:.2} s", time.as_secs_f64())
    }
}

/// The extension of a file that holds a body of this type, for its colors in the editor.
pub fn extension(content_type: &str, body: &[u8]) -> &'static str {
    let kind = content_type.to_ascii_lowercase();
    if kind.contains("json") || pretty_is_json(body) {
        "json"
    } else if kind.contains("html") {
        "html"
    } else if kind.contains("xml") {
        "xml"
    } else if kind.contains("javascript") {
        "js"
    } else if kind.contains("css") {
        "css"
    } else {
        "txt"
    }
}

fn pretty_is_json(body: &[u8]) -> bool {
    matches!(
        body.iter().find(|b| !b.is_ascii_whitespace()),
        Some(b'{' | b'[')
    ) && serde_json::from_slice::<serde_json::Value>(body).is_ok()
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/http/send/tests.rs"]
mod tests;
