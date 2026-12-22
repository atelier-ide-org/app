//! Reads the requests of an `.http` file, as the HTTP Client of IntelliJ writes them, and puts
//! the values of the variables in their `{{name}}`.
//!
//! ```http
//! @host = localhost:8080
//!
//! ### Log in
//! # @name login
//! POST http://{{host}}/login HTTP/1.1
//! Content-Type: application/json
//!
//! {"user": "{{user}}"}
//! ```

use std::collections::BTreeMap;
use std::ops::Range;

/// The methods a request line can start with; without one, the request is a GET.
pub const METHODS: [&str; 9] = [
    "GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS", "TRACE", "CONNECT",
];

/// Where the body of a request comes from.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Body {
    #[default]
    None,
    /// The text after the headers, its variables not filled yet.
    Text(String),
    /// `< ./file`: the file as it is, relative to the `.http` file. `substitute` for `<@`, whose
    /// variables are filled.
    File { path: String, substitute: bool },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// `# @name login`, else the text after `###`.
    pub name: Option<String>,
    /// The line of the method (0-based), where the run icon goes.
    pub line: usize,
    /// The lines of the request, from the `###` before it to the one after it (excluded).
    pub lines: Range<usize>,
    pub method: String,
    pub url: String,
    /// `HTTP/1.1` when written.
    pub version: Option<String>,
    pub headers: Vec<(String, String)>,
    pub body: Body,
}

impl Request {
    /// What the run icon and the history call it.
    pub fn title(&self) -> String {
        match &self.name {
            Some(name) => name.clone(),
            None => format!("{} {}", self.method, self.url),
        }
    }
}

/// The requests of a file and its variables (`@name = value`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HttpFile {
    pub requests: Vec<Request>,
    pub variables: Vec<(String, String)>,
}

impl HttpFile {
    /// The request whose lines hold `line` (0-based): the one under the caret. Above the first
    /// request (the variables of the file), the first one.
    pub fn at_line(&self, line: usize) -> Option<&Request> {
        self.requests
            .iter()
            .find(|r| r.lines.contains(&line))
            .or_else(|| self.requests.iter().rev().find(|r| r.line <= line))
            .or_else(|| self.requests.first())
    }
}

fn comment(line: &str) -> Option<&str> {
    let line = line.trim_start();
    line.strip_prefix('#')
        .or_else(|| line.strip_prefix("//"))
        .map(str::trim)
}

/// `@name value`, `@name=value` or `@name = value` of a comment: `("name", "value")`.
fn tag(comment: &str) -> Option<(&str, &str)> {
    let rest = comment.strip_prefix('@')?;
    let end = rest
        .find(|c: char| c.is_whitespace() || c == '=')
        .unwrap_or(rest.len());
    let (key, value) = rest.split_at(end);
    let value = value.trim_start();
    let value = value.strip_prefix('=').unwrap_or(value).trim();
    Some((key, value))
}

/// `@host = localhost` outside of a comment.
fn definition(line: &str) -> Option<(String, String)> {
    let rest = line.trim_start().strip_prefix('@')?;
    let (name, value) = rest.split_once('=')?;
    let name = name.trim();
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '$'));
    valid.then(|| (name.to_string(), value.trim().to_string()))
}

/// `METHOD URL [HTTP/x]`, or only the URL for a GET.
fn request_line(line: &str) -> Option<(String, String, Option<String>)> {
    let mut words: Vec<&str> = line.split_whitespace().collect();
    let first = *words.first()?;
    let method = match METHODS.iter().find(|m| first.eq_ignore_ascii_case(m)) {
        Some(method) if words.len() > 1 => {
            words.remove(0);
            method.to_string()
        }
        Some(_) => return None,
        None => "GET".to_string(),
    };
    let version = match words.last() {
        Some(last) if words.len() > 1 && last.to_ascii_uppercase().starts_with("HTTP/") => {
            let version = last.to_string();
            words.pop();
            Some(version)
        }
        _ => None,
    };
    // An address with spaces in it, as written.
    Some((method, words.join(" "), version))
}

#[derive(PartialEq)]
enum State {
    /// Before the request line: comments, its name, variables.
    Before,
    Headers,
    Body,
}

/// Reads the requests of an `.http` file.
pub fn parse(text: &str) -> HttpFile {
    let lines: Vec<&str> = text.lines().collect();
    let mut file = HttpFile::default();
    // The blocks between the `###` lines.
    let mut starts: Vec<usize> = vec![0];
    for (index, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("###") && index > 0 {
            starts.push(index);
        }
    }
    starts.push(lines.len());
    for pair in starts.windows(2) {
        let block = pair[0]..pair[1];
        if let Some(request) = parse_block(&lines, block, &mut file.variables) {
            file.requests.push(request);
        }
    }
    file
}

fn parse_block(
    lines: &[&str],
    block: Range<usize>,
    variables: &mut Vec<(String, String)>,
) -> Option<Request> {
    let mut state = State::Before;
    let mut name: Option<String> = None;
    let mut request: Option<Request> = None;
    let mut body: Vec<&str> = Vec::new();
    let mut in_handler = false;
    for index in block.clone() {
        let line = lines[index];
        let trimmed = line.trim();
        match state {
            State::Before => {
                if let Some(title) = trimmed.strip_prefix("###") {
                    let title = title.trim();
                    if !title.is_empty() && name.is_none() {
                        name = Some(title.to_string());
                    }
                    continue;
                }
                if trimmed.is_empty() {
                    continue;
                }
                if let Some(text) = comment(line) {
                    if let Some(("name", value)) = tag(text)
                        && !value.is_empty()
                    {
                        name = Some(value.to_string());
                    }
                    continue;
                }
                if let Some(variable) = definition(line) {
                    variables.push(variable);
                    continue;
                }
                let (method, url, version) = request_line(trimmed)?;
                request = Some(Request {
                    name: name.take(),
                    line: index,
                    lines: block.clone(),
                    method,
                    url,
                    version,
                    headers: Vec::new(),
                    body: Body::None,
                });
                state = State::Headers;
            }
            State::Headers => {
                let request = request.as_mut()?;
                if trimmed.is_empty() {
                    state = State::Body;
                    continue;
                }
                // The query string continued on an indented line.
                if line.starts_with(char::is_whitespace)
                    && (trimmed.starts_with('?') || trimmed.starts_with('&'))
                    && request.headers.is_empty()
                {
                    request.url.push_str(trimmed);
                    continue;
                }
                if comment(line).is_some() {
                    continue;
                }
                if let Some((key, value)) = trimmed.split_once(':') {
                    request
                        .headers
                        .push((key.trim().to_string(), value.trim().to_string()));
                }
            }
            State::Body => {
                // `> {% … %}`: a response handler, which the client does not run.
                if in_handler {
                    if trimmed.ends_with("%}") {
                        in_handler = false;
                    }
                    continue;
                }
                if trimmed.starts_with("> {%") || trimmed.starts_with(">{%") {
                    in_handler = !trimmed.ends_with("%}");
                    continue;
                }
                if trimmed.starts_with("> ") || trimmed.starts_with("<> ") {
                    continue;
                }
                body.push(line);
            }
        }
    }
    let mut request = request?;
    while body.last().is_some_and(|l| l.trim().is_empty()) {
        body.pop();
    }
    while body.first().is_some_and(|l| l.trim().is_empty()) {
        body.remove(0);
    }
    request.body = match body.as_slice() {
        [] => Body::None,
        [only] if only.trim_start().starts_with('<') => {
            let rest = only.trim_start()[1..].to_string();
            match rest.strip_prefix('@') {
                Some(path) => Body::File {
                    path: path.trim().to_string(),
                    substitute: true,
                },
                None => Body::File {
                    path: rest.trim().to_string(),
                    substitute: false,
                },
            }
        }
        lines => Body::Text(lines.join("\n")),
    };
    Some(request)
}

/// The values of the variables of a request: the environment chosen, then the variables of the
/// file, which win.
#[derive(Clone, Debug, Default)]
pub struct Variables {
    pub values: BTreeMap<String, String>,
}

impl Variables {
    pub fn new(environment: &BTreeMap<String, String>, file: &[(String, String)]) -> Self {
        let mut values = environment.clone();
        for (name, value) in file {
            values.insert(name.clone(), value.clone());
        }
        Self { values }
    }

    /// The value of a variable, its own variables filled (up to a depth, against loops); the
    /// dynamic ones (`$uuid`, `$timestamp`…) are made anew each time.
    pub fn get(&self, name: &str) -> Option<String> {
        self.get_at(name, 0)
    }

    fn get_at(&self, name: &str, depth: usize) -> Option<String> {
        if let Some(value) = dynamic(name) {
            return Some(value);
        }
        let value = self.values.get(name)?;
        if depth > 8 || !value.contains("{{") {
            return Some(value.clone());
        }
        let (filled, _) = fill(value, &|inner| self.get_at(inner, depth + 1));
        Some(filled)
    }

    /// Fills the `{{name}}` of a text; the names no variable has are returned, left as written.
    pub fn substitute(&self, text: &str) -> (String, Vec<String>) {
        fill(text, &|name| self.get(name))
    }
}

/// Puts the value of each `{{name}}` of `text`; the names `lookup` does not know stay as they
/// are, and are returned once each.
pub fn fill(text: &str, lookup: &dyn Fn(&str) -> Option<String>) -> (String, Vec<String>) {
    let mut out = String::with_capacity(text.len());
    let mut unknown: Vec<String> = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let Some(end) = after.find("}}") else {
            out.push_str(&rest[start..]);
            rest = "";
            break;
        };
        let name = after[..end].trim();
        match lookup(name) {
            Some(value) if !name.is_empty() => out.push_str(&value),
            _ => {
                out.push_str(&rest[start..start + 2 + end + 2]);
                if !unknown.iter().any(|u| u == name) {
                    unknown.push(name.to_string());
                }
            }
        }
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    (out, unknown)
}

/// `$uuid`, `$timestamp`, `$isoTimestamp`, `$randomInt` and `$processEnv NAME`, as in IntelliJ.
fn dynamic(name: &str) -> Option<String> {
    let name = name.trim();
    if !name.starts_with('$') {
        return None;
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    match name.split_whitespace().collect::<Vec<_>>().as_slice() {
        ["$uuid"] | ["$random.uuid"] => Some(uuid()),
        ["$timestamp"] => Some(now.as_secs().to_string()),
        ["$isoTimestamp"] => Some(iso_timestamp(now.as_secs())),
        ["$randomInt"] => Some((random() % 1000).to_string()),
        ["$processEnv", variable] => Some(std::env::var(variable).unwrap_or_default()),
        _ => None,
    }
}

fn random() -> u64 {
    use std::hash::BuildHasher;
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let count = COUNTER.fetch_add(1, Ordering::Relaxed);
    foldhash::fast::FixedState::with_seed(count).hash_one((nanos, count, std::process::id()))
}

/// A random UUID, version 4.
pub fn uuid() -> String {
    let (a, b) = (random(), random());
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&a.to_be_bytes());
    bytes[8..].copy_from_slice(&b.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// `2024-05-01T12:00:00Z` for seconds since 1970, in UTC.
pub fn iso_timestamp(seconds: u64) -> String {
    let days = (seconds / 86_400) as i64;
    let time = seconds % 86_400;
    // From the days since 1970 to the date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        time / 3600,
        time % 3600 / 60,
        time % 60
    )
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/http/parse/tests.rs"]
mod tests;
