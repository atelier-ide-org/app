//! cURL and the requests of `.http` files: Import from cURL reads a `curl` command as copied
//! from a browser or a documentation (bash, PowerShell or cmd) into a request; Copy as cURL
//! writes a request as a `curl` command.

/// A request read from a `curl` command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Curl {
    pub method: String,
    pub url: String,
    pub headers: Vec<(String, String)>,
    /// The body as written, or the file it is read from (`-d @file`).
    pub body: Option<CurlBody>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CurlBody {
    Text(String),
    File(String),
}

/// The shell a command was written for, from what it looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shell {
    Posix,
    PowerShell,
    Cmd,
}

fn shell_of(command: &str) -> Shell {
    if command.contains("^\n") || command.contains("^\r\n") || command.contains("^\"") {
        Shell::Cmd
    } else if command.contains("`\n")
        || command.contains("`\r\n")
        || command.to_ascii_lowercase().contains("curl.exe")
    {
        Shell::PowerShell
    } else {
        Shell::Posix
    }
}

/// The text of a command of cmd as the program gets it: its lines joined (`^` at their end) and
/// its `^` escapes taken off.
fn cmd_unescape(command: &str) -> String {
    let mut out = String::with_capacity(command.len());
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '^' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('\r') => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
            }
            Some('\n') | None => {}
            Some(next) => out.push(next),
        }
    }
    out
}

/// The words of a command line, its quotes taken off as its shell does: bash (`\` at the end of a
/// line, `'…'`, `"…"` with `\` escapes), PowerShell (`` ` `` at the end of a line, `''` in single
/// quotes) and cmd (`^` escapes, then the quotes of Windows programs, `\"` and `""`).
pub fn words(command: &str) -> Vec<String> {
    let shell = shell_of(command);
    let command = match shell {
        Shell::Cmd => cmd_unescape(command),
        _ => command.to_string(),
    };
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = command.chars().peekable();
    while let Some(c) = chars.next() {
        match (shell, c) {
            // A line continued.
            (Shell::Posix, '\\') if matches!(chars.peek(), Some('\n' | '\r')) => {
                skip_line_end(&mut chars);
            }
            (Shell::PowerShell, '`') if matches!(chars.peek(), Some('\n' | '\r')) => {
                skip_line_end(&mut chars);
            }
            (Shell::Posix, '\\') => {
                word.extend(chars.next());
                started = true;
            }
            (Shell::Cmd, '\\') if chars.peek() == Some(&'"') => {
                word.extend(chars.next());
                started = true;
            }
            // `$'…'` of bash, with its escapes (what a browser copies when the body needs them).
            (Shell::Posix, '$') if chars.peek() == Some(&'\'') => {
                chars.next();
                started = true;
                while let Some(c) = chars.next() {
                    match c {
                        '\'' => break,
                        '\\' => match chars.next() {
                            Some('n') => word.push('\n'),
                            Some('t') => word.push('\t'),
                            Some('r') => word.push('\r'),
                            Some('u') => {
                                let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                                word.extend(
                                    u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32),
                                );
                            }
                            Some(next) => word.push(next),
                            None => {}
                        },
                        c => word.push(c),
                    }
                }
            }
            (Shell::Posix | Shell::PowerShell, '\'') => {
                started = true;
                while let Some(c) = chars.next() {
                    if c != '\'' {
                        word.push(c);
                    } else if shell == Shell::PowerShell && chars.peek() == Some(&'\'') {
                        // PowerShell doubles a quote inside single quotes.
                        chars.next();
                        word.push('\'');
                    } else {
                        break;
                    }
                }
            }
            (_, '"') => {
                started = true;
                while let Some(c) = chars.next() {
                    match (shell, c) {
                        (Shell::Cmd, '"') if chars.peek() == Some(&'"') => {
                            chars.next();
                            word.push('"');
                        }
                        (_, '"') => break,
                        (Shell::Posix, '\\')
                            if matches!(chars.peek(), Some('"' | '\\' | '$' | '`')) =>
                        {
                            word.extend(chars.next());
                        }
                        (Shell::Cmd, '\\') if chars.peek() == Some(&'"') => {
                            word.extend(chars.next());
                        }
                        (Shell::PowerShell, '`') => match chars.next() {
                            Some('n') => word.push('\n'),
                            Some('t') => word.push('\t'),
                            Some(next) => word.push(next),
                            None => {}
                        },
                        (_, c) => word.push(c),
                    }
                }
            }
            (_, c) if c.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            (_, c) => {
                word.push(c);
                started = true;
            }
        }
    }
    if started {
        words.push(word);
    }
    words
}

fn skip_line_end(chars: &mut std::iter::Peekable<std::str::Chars>) {
    if chars.peek() == Some(&'\r') {
        chars.next();
    }
    if chars.peek() == Some(&'\n') {
        chars.next();
    }
}

/// The options of curl that take a value, short and long, besides those read.
const SKIPPED_WITH_VALUE: [&str; 22] = [
    "-o",
    "--output",
    "-m",
    "--max-time",
    "--connect-timeout",
    "-x",
    "--proxy",
    "--retry",
    "-w",
    "--write-out",
    "-c",
    "--cookie-jar",
    "--cacert",
    "--cert",
    "--key",
    "-E",
    "-T",
    "--upload-file",
    "--resolve",
    "--limit-rate",
    "-K",
    "--config",
];

/// The short options that take a value, which may be stuck to them (`-XPOST`).
const SHORT_WITH_VALUE: &str = "XHdubAeoxmwcEKTF";

/// `Basic` authorization of `user:password`.
fn basic(credentials: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = credentials.as_bytes();
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(TABLE[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    format!("Basic {out}")
}

/// Reads a `curl` command.
pub fn parse(command: &str) -> Result<Curl, String> {
    let words = words(command.trim());
    let mut words = words.into_iter().peekable();
    match words.next() {
        Some(first) if is_curl(&first) => {}
        _ => return Err(tr!("http.curl_not_curl").into()),
    }
    let mut curl = Curl::default();
    let mut method: Option<String> = None;
    let mut data: Vec<String> = Vec::new();
    let mut file: Option<String> = None;
    let mut get = false;
    let mut json = false;
    while let Some(word) = words.next() {
        // `--header=value`, `-XPOST`: the option and its value.
        let (option, stuck) = match word.split_once('=') {
            Some((option, value)) if word.starts_with("--") => {
                (option.to_string(), Some(value.to_string()))
            }
            _ if word.len() > 2
                && word.starts_with('-')
                && !word.starts_with("--")
                && word
                    .chars()
                    .nth(1)
                    .is_some_and(|c| SHORT_WITH_VALUE.contains(c)) =>
            {
                (word[..2].to_string(), Some(word[2..].to_string()))
            }
            _ => (word.clone(), None),
        };
        let mut value = || stuck.clone().or_else(|| words.next()).unwrap_or_default();
        match option.as_str() {
            "-X" | "--request" => method = Some(value().to_ascii_uppercase()),
            "-H" | "--header" => {
                let header = value();
                if let Some((name, value)) = header.split_once(':') {
                    curl.headers
                        .push((name.trim().to_string(), value.trim().to_string()));
                }
            }
            "-d" | "--data" | "--data-ascii" | "--data-binary" | "--data-urlencode" => {
                let value = value();
                match value.strip_prefix('@') {
                    Some(path) if option != "--data-urlencode" => file = Some(path.to_string()),
                    _ => data.push(value),
                }
            }
            "--data-raw" => data.push(value()),
            "--json" => {
                json = true;
                let value = value();
                match value.strip_prefix('@') {
                    Some(path) => file = Some(path.to_string()),
                    None => data.push(value),
                }
            }
            "-u" | "--user" => {
                let credentials = value();
                curl.headers
                    .push(("Authorization".into(), basic(&credentials)));
            }
            "-A" | "--user-agent" => curl.headers.push(("User-Agent".into(), value())),
            "-e" | "--referer" => curl.headers.push(("Referer".into(), value())),
            "-b" | "--cookie" => curl.headers.push(("Cookie".into(), value())),
            "--url" => curl.url = value(),
            "-G" | "--get" => get = true,
            "-I" | "--head" => method = Some("HEAD".into()),
            "-F" | "--form" | "--form-string" => {
                return Err(tr!("http.curl_form").into());
            }
            option if SKIPPED_WITH_VALUE.contains(&option) => {
                value();
            }
            option if option.starts_with('-') && option.len() > 1 => {}
            _ if curl.url.is_empty() => curl.url = word,
            _ => {}
        }
    }
    if curl.url.is_empty() {
        return Err(tr!("http.curl_no_url").into());
    }
    let has_header = |headers: &[(String, String)], name: &str| {
        headers.iter().any(|(n, _)| n.eq_ignore_ascii_case(name))
    };
    if json {
        for name in ["Content-Type", "Accept"] {
            if !has_header(&curl.headers, name) {
                curl.headers.push((name.into(), "application/json".into()));
            }
        }
    }
    let body = data.join("&");
    if get {
        if !body.is_empty() {
            let separator = if curl.url.contains('?') { '&' } else { '?' };
            curl.url = format!("{}{separator}{body}", curl.url);
        }
    } else if let Some(file) = file {
        curl.body = Some(CurlBody::File(file));
    } else if !data.is_empty() {
        if !json && !has_header(&curl.headers, "Content-Type") {
            curl.headers.push((
                "Content-Type".into(),
                "application/x-www-form-urlencoded".into(),
            ));
        }
        curl.body = Some(CurlBody::Text(body));
    }
    curl.method = match (method, &curl.body, get) {
        (Some(method), _, _) => method,
        (None, Some(_), false) => "POST".into(),
        _ => "GET".into(),
    };
    Ok(curl)
}

fn is_curl(word: &str) -> bool {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    name.eq_ignore_ascii_case("curl") || name.eq_ignore_ascii_case("curl.exe")
}

/// The request of an `.http` file a `curl` command makes.
pub fn to_http(curl: &Curl) -> String {
    let mut text = format!("{} {}\n", curl.method, curl.url);
    for (name, value) in &curl.headers {
        text.push_str(&format!("{name}: {value}\n"));
    }
    match &curl.body {
        Some(CurlBody::Text(body)) => {
            text.push('\n');
            text.push_str(&pretty_json(body).unwrap_or_else(|| body.clone()));
            text.push('\n');
        }
        Some(CurlBody::File(file)) => text.push_str(&format!("\n< {file}\n")),
        None => {}
    }
    text
}

/// A JSON body indented, as it is easier to edit.
fn pretty_json(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    (value.is_object() || value.is_array())
        .then(|| serde_json::to_string_pretty(&value).ok())
        .flatten()
}

/// A word quoted for a POSIX shell: as it is when it needs no quotes.
fn quote(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@%+,".contains(c));
    match plain {
        true => word.to_string(),
        false => format!("'{}'", word.replace('\'', r"'\''")),
    }
}

/// A request as a `curl` command for a POSIX shell, one option a line.
pub fn to_curl(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&str>,
) -> String {
    let mut parts = vec![format!("curl {}", quote(url))];
    let implied = match body {
        Some(_) => method == "POST",
        None => method == "GET",
    };
    if !implied {
        parts.push(format!("-X {}", quote(method)));
    }
    for (name, value) in headers {
        parts.push(format!("-H {}", quote(&format!("{name}: {value}"))));
    }
    if let Some(body) = body {
        parts.push(format!("--data-raw {}", quote(body)));
    }
    parts.join(" \\\n  ")
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/http/curl/tests.rs"]
mod tests;
