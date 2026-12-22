//! The providers of the assistant, one file each, and what they share: the HTTP calls through
//! `ureq`, the reading of a streamed answer line by line, the messages of the errors (with the
//! API key taken out) and the chat prompt of the completion for the APIs without
//! fill-in-the-middle.
//!
//! The request bodies and the reading of each line of a stream are pure functions, tested
//! without the network.

pub mod anthropic;
pub mod gemini;
pub mod mistral;
pub mod ollama;
pub mod openai;

use super::{ChatRequest, Event, Message, ProviderConfig, ProviderKind, Role, Use};
use serde_json::Value;
use std::io::BufRead as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

impl ProviderKind {
    /// Every kind, in the order the Add menu lists them.
    pub const ALL: [ProviderKind; 6] = [
        ProviderKind::Anthropic,
        ProviderKind::OpenAi,
        ProviderKind::Gemini,
        ProviderKind::Mistral,
        ProviderKind::Ollama,
        ProviderKind::OpenAiCompatible,
    ];

    /// The name of the kind, the default name of a provider of this kind.
    pub fn label(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "Anthropic",
            ProviderKind::OpenAi => "OpenAI",
            ProviderKind::OpenAiCompatible => tr!("ai.openai_compatible"),
            ProviderKind::Gemini => "Google Gemini",
            ProviderKind::Mistral => "Mistral",
            ProviderKind::Ollama => "Ollama",
        }
    }

    /// The start of the ids of the providers of this kind.
    pub fn id_stem(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::OpenAi => "openai",
            ProviderKind::OpenAiCompatible => "openai-compatible",
            ProviderKind::Gemini => "gemini",
            ProviderKind::Mistral => "mistral",
            ProviderKind::Ollama => "ollama",
        }
    }

    /// The address of the API when the provider gives none.
    pub fn default_base_url(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "https://api.anthropic.com",
            ProviderKind::OpenAi => "https://api.openai.com/v1",
            // LM Studio's; OpenRouter, Groq… have theirs written by the user.
            ProviderKind::OpenAiCompatible => "http://localhost:1234/v1",
            ProviderKind::Gemini => "https://generativelanguage.googleapis.com",
            ProviderKind::Mistral => "https://api.mistral.ai/v1",
            ProviderKind::Ollama => "http://localhost:11434",
        }
    }

    /// Whether the API wants a key: a local Ollama does not, an OpenAI-compatible server may.
    pub fn needs_key(self) -> bool {
        !matches!(self, ProviderKind::Ollama | ProviderKind::OpenAiCompatible)
    }

    /// Whether a key can be given at all.
    pub fn takes_key(self) -> bool {
        self != ProviderKind::Ollama
    }

    /// The environment variable read when no key is saved for a provider of this kind.
    pub fn env_var(self) -> Option<&'static str> {
        match self {
            ProviderKind::Anthropic => Some("ANTHROPIC_API_KEY"),
            ProviderKind::OpenAi => Some("OPENAI_API_KEY"),
            ProviderKind::Gemini => Some("GEMINI_API_KEY"),
            ProviderKind::Mistral => Some("MISTRAL_API_KEY"),
            ProviderKind::OpenAiCompatible | ProviderKind::Ollama => None,
        }
    }

    /// The models offered before the list of the provider is fetched.
    pub fn suggested_models(self) -> &'static [&'static str] {
        match self {
            ProviderKind::Anthropic => {
                &["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
            }
            ProviderKind::OpenAi => &["gpt-5", "gpt-5-mini"],
            ProviderKind::OpenAiCompatible => &[],
            ProviderKind::Gemini => &["gemini-2.5-pro", "gemini-2.5-flash"],
            ProviderKind::Mistral => &["mistral-large-latest", "codestral-latest"],
            ProviderKind::Ollama => &["qwen2.5-coder"],
        }
    }

    /// The model used for `what` when the user chose none; empty when the kind has none.
    pub fn default_model(self, what: Use) -> &'static str {
        let fast = matches!(what, Use::Completion);
        match self {
            ProviderKind::Anthropic => match what {
                Use::Completion => "claude-haiku-5-5",
                Use::CommitMessage => "claude-sonnet-5-5",
                Use::Chat | Use::Actions => "claude-opus-5-5",
            },
            ProviderKind::OpenAi if fast => "gpt-5-mini",
            ProviderKind::OpenAi => "gpt-5",
            ProviderKind::OpenAiCompatible => "",
            ProviderKind::Gemini if fast => "gemini-2.5-flash",
            ProviderKind::Gemini => "gemini-2.5-pro",
            ProviderKind::Mistral if fast => "codestral-latest",
            ProviderKind::Mistral => "mistral-large-latest",
            ProviderKind::Ollama => "qwen2.5-coder",
        }
    }
}

/// The address of the API of `config`: its own, else the kind's, without a final `/`.
pub fn base_url(config: &ProviderConfig) -> String {
    config
        .base_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
        .unwrap_or(config.kind.default_base_url())
        .trim_end_matches('/')
        .to_string()
}

/// How long a connection may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long the headers of an answer may take: a large prompt is read before the first byte.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(180);
/// How long a call that is not streamed may take (the list of the models, a completion).
const SHORT_TIMEOUT: Duration = Duration::from_secs(60);

fn agent(whole: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_recv_response(Some(RESPONSE_TIMEOUT))
        .timeout_global(whole)
        .user_agent("Atelier-IDE")
        .build()
        .into()
}

/// `text` with the key, when it is there, replaced by `***`: what the user sees never has it.
pub fn redact(text: &str, key: Option<&str>) -> String {
    match key.map(str::trim).filter(|k| k.len() >= 4) {
        Some(key) => text.replace(key, "***"),
        None => text.to_string(),
    }
}

/// The message of an HTTP error: the status and what the API says in its body.
pub fn api_error(status: u16, body: &str) -> String {
    let message = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|json| error_message(&json))
        .unwrap_or_else(|| {
            let body = body.trim();
            match body.char_indices().nth(300) {
                Some((end, _)) => format!("{}…", &body[..end]),
                None => body.to_string(),
            }
        });
    let message = match message.is_empty() {
        true => status_text(status).to_string(),
        false => message,
    };
    trf!("ai.http_error", status = status, message = message)
}

/// The message in a JSON error of any of the APIs: `error.message` (Anthropic, OpenAI,
/// Gemini), `error` (Ollama), `message` or `detail` (Mistral).
pub fn error_message(json: &Value) -> Option<String> {
    let error = json.get("error");
    let text = error
        .and_then(|e| e.get("message"))
        .and_then(Value::as_str)
        .or_else(|| error.and_then(Value::as_str))
        .or_else(|| json.get("message").and_then(Value::as_str))
        .or_else(|| json.get("detail").and_then(Value::as_str));
    match text {
        Some(text) => Some(text.to_string()),
        // FastAPI's list of the fields that are wrong.
        None => json
            .get("detail")
            .filter(|d| d.is_array() || d.is_object())
            .map(Value::to_string),
    }
}

fn status_text(status: u16) -> &'static str {
    match status {
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        429 => "Too Many Requests",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        529 => "Overloaded",
        _ => "",
    }
}

fn transport_error(error: &ureq::Error, url: &str, key: Option<&str>) -> String {
    let host = ureq::http::Uri::try_from(url)
        .ok()
        .and_then(|uri| uri.authority().map(|a| a.to_string()))
        .unwrap_or_else(|| url.to_string());
    let text = match error {
        ureq::Error::HostNotFound => trf!("ai.host_not_found", host = host),
        ureq::Error::ConnectionFailed => trf!("ai.connection_failed", host = host),
        ureq::Error::Timeout(_) => trf!("ai.timeout", host = host),
        other => trf!("ai.request_failed", host = host, error = other),
    };
    redact(&text, key)
}

/// A request to send: its address, headers and JSON body (none for a GET).
pub struct Call<'a> {
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<&'a Value>,
    /// The key, taken out of any message.
    pub key: Option<&'a str>,
}

impl Call<'_> {
    fn run(&self, whole: Option<Duration>) -> Result<ureq::http::Response<ureq::Body>, String> {
        let agent = agent(whole);
        let method = match self.body {
            Some(_) => ureq::http::Method::POST,
            None => ureq::http::Method::GET,
        };
        let mut builder = ureq::http::Request::builder()
            .method(method)
            .uri(self.url.as_str());
        for (name, value) in &self.headers {
            builder = builder.header(*name, value.as_str());
        }
        let sent = match self.body {
            Some(body) => builder
                .header("content-type", "application/json")
                .body(body.to_string())
                .map(|request| agent.run(request)),
            None => builder
                .body(ureq::SendBody::none())
                .map(|request| agent.run(request)),
        };
        let mut response = sent
            .map_err(|e| redact(&e.to_string(), self.key))?
            .map_err(|e| transport_error(&e, &self.url, self.key))?;
        let status = response.status().as_u16();
        if status >= 400 {
            let body = response
                .body_mut()
                .with_config()
                .limit(1 << 20)
                .lossy_utf8(true)
                .read_to_string()
                .unwrap_or_default();
            return Err(redact(&api_error(status, &body), self.key));
        }
        Ok(response)
    }

    /// Sends the request and reads its JSON answer.
    pub fn json(&self) -> Result<Value, String> {
        let mut response = self.run(Some(SHORT_TIMEOUT))?;
        let text = response
            .body_mut()
            .with_config()
            .limit(32 << 20)
            .lossy_utf8(true)
            .read_to_string()
            .map_err(|e| transport_error(&e, &self.url, self.key))?;
        serde_json::from_str(&text).map_err(|e| trf!("ai.bad_answer", error = e))
    }

    /// Sends the request and gives each line of its answer to `parser`, as it comes, until the
    /// answer ends, fails or `cancelled` turns true (then without a final event).
    pub fn stream(
        &self,
        parser: &mut dyn LineParser,
        cancelled: &AtomicBool,
        sink: &mut dyn FnMut(Event),
    ) {
        let response = match self.run(None) {
            Ok(response) => response,
            Err(error) => return sink(Event::Error(error)),
        };
        let reader = std::io::BufReader::new(response.into_body().into_reader());
        for line in reader.lines() {
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let line = match line {
                Ok(line) => line,
                Err(error) => {
                    let text = trf!("ai.read_failed", error = error);
                    return sink(Event::Error(redact(&text, self.key)));
                }
            };
            for event in parser.line(&line) {
                let end = matches!(event, Event::Done { .. } | Event::Error(_));
                sink(match event {
                    Event::Error(text) => Event::Error(redact(&text, self.key)),
                    event => event,
                });
                if end {
                    return;
                }
            }
        }
        if !cancelled.load(Ordering::Relaxed) {
            for event in parser.end() {
                sink(event);
            }
        }
    }
}

/// Reads a streamed answer, one line at a time; pure, so the tests feed it lines.
pub trait LineParser {
    /// The events of one line. A [`Event::Done`] or an [`Event::Error`] ends the answer.
    fn line(&mut self, line: &str) -> Vec<Event>;
    /// The events when the answer stops without saying it is complete.
    fn end(&mut self) -> Vec<Event>;
}

/// The data of a line of a server-sent event stream (`data: {...}`); None for the other lines
/// (`event:`, comments, blank lines).
pub fn sse_data(line: &str) -> Option<&str> {
    let data = line.strip_prefix("data:")?;
    Some(data.strip_prefix(' ').unwrap_or(data).trim_end())
}

/// What is shown in the answer when the model declines to answer.
pub fn refusal_text(had_text: bool) -> String {
    match had_text {
        true => format!("\n\n{}", tr!("ai.refused")),
        false => tr!("ai.refused").to_string(),
    }
}

/// The end of an answer that stopped without saying so: complete when text came, an error
/// otherwise.
pub fn unfinished(
    had_text: bool,
    stop: Option<String>,
    input_tokens: u64,
    output_tokens: u64,
) -> Vec<Event> {
    match had_text || stop.is_some() {
        true => vec![Event::Done {
            stop,
            input_tokens,
            output_tokens,
        }],
        false => vec![Event::Error(tr!("ai.cut_short").to_string())],
    }
}

/// The most of the code before the caret a completion sends, in characters.
const PREFIX_CHARS: usize = 8000;
/// The most of the code after the caret.
const SUFFIX_CHARS: usize = 3000;
/// The longest completion asked for, in tokens.
pub const COMPLETION_TOKENS: u32 = 256;

/// The last `max` characters of `text`.
pub fn tail(text: &str, max: usize) -> &str {
    match text.char_indices().rev().nth(max.saturating_sub(1)) {
        Some((start, _)) if max > 0 => &text[start..],
        _ if max == 0 => "",
        _ => text,
    }
}

/// The first `max` characters of `text`.
pub fn head(text: &str, max: usize) -> &str {
    match text.char_indices().nth(max) {
        Some((end, _)) => &text[..end],
        None => text,
    }
}

/// The code around the caret, cut to what a completion sends.
pub fn completion_context<'a>(prefix: &'a str, suffix: &'a str) -> (&'a str, &'a str) {
    (tail(prefix, PREFIX_CHARS), head(suffix, SUFFIX_CHARS))
}

/// The marker of the caret in the prompt of a completion through chat.
pub const CARET: &str = "<CURSOR>";

/// The chat request that asks for the code at the caret, for the APIs without
/// fill-in-the-middle.
pub fn completion_request(model: &str, prefix: &str, suffix: &str, language: &str) -> ChatRequest {
    let (prefix, suffix) = completion_context(prefix, suffix);
    let language = match language.trim() {
        "" => "code",
        language => language,
    };
    ChatRequest {
        model: model.to_string(),
        system: Some(format!(
            "You are a code completion engine. You are given a {language} file with the caret \
             marked {CARET}. Answer with only the code to insert at {CARET}: no explanation, no \
             Markdown code fence, and nothing of the code before or after the caret. Answer with \
             nothing when there is nothing useful to insert."
        )),
        messages: vec![Message {
            role: Role::User,
            content: format!("{prefix}{CARET}{suffix}"),
        }],
        max_tokens: COMPLETION_TOKENS,
    }
}

/// The code of a chat answer to a completion: without the Markdown fence a model may put around
/// it, nor the final line break.
pub fn strip_fences(answer: &str) -> String {
    let trimmed = answer.trim();
    let code = match trimmed.strip_prefix("```") {
        Some(rest) => {
            // The language after the opening fence.
            let body = rest.split_once('\n').map_or("", |(_, body)| body);
            body.strip_suffix("```").unwrap_or(body)
        }
        None => answer,
    };
    code.trim_end_matches(['\n', '\r']).to_string()
}

/// Runs a completion through `chat` (an answer collected whole), for the APIs without
/// fill-in-the-middle.
pub fn complete_by_chat(
    provider: &dyn super::Provider,
    model: &str,
    prefix: &str,
    suffix: &str,
    language: &str,
) -> Result<String, String> {
    let request = completion_request(model, prefix, suffix, language);
    let mut text = String::new();
    let mut error = None;
    provider.chat(
        &request,
        &AtomicBool::new(false),
        &mut |event| match event {
            Event::Text(piece) => text.push_str(&piece),
            Event::Error(e) => error = Some(e),
            Event::Done { .. } => {}
        },
    );
    match error {
        Some(error) => Err(error),
        None => Ok(strip_fences(&text)),
    }
}

/// The ids of `data[].id`, sorted: the list of the models of Anthropic, OpenAI and Mistral.
pub fn data_ids(json: &Value) -> Vec<String> {
    let mut ids: Vec<String> = json
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|model| model.get("id").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The number at `pointer` in `json`, 0 when there is none.
pub fn count(json: &Value, pointer: &str) -> u64 {
    json.pointer(pointer).and_then(Value::as_u64).unwrap_or(0)
}

#[cfg(test)]
#[path = "../../../../test/features/ai/providers/mod_tests.rs"]
mod tests;
