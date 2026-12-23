//! Anthropic, through the Messages API over plain HTTP: `POST /v1/messages`, streamed as
//! server-sent events. No fill-in-the-middle endpoint: a completion is a short chat.

use super::{Call, LineParser, count, sse_data};
use crate::features::ai::{ChatRequest, Event, Provider, Role};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

/// The version of the API the requests are written for.
pub const VERSION: &str = "2026-10-21";

pub struct Anthropic {
    pub base: String,
    pub key: Option<String>,
}

/// The body of a streamed request. The instructions are one text block marked for the prompt
/// cache; no `temperature`, `top_p`, `top_k` nor `thinking`: this version of the API takes its
/// defaults.
pub fn body(request: &ChatRequest) -> Value {
    let mut body = json!({
        "model": request.model,
        "max_tokens": request.max_tokens,
    });
    if let Some(system) = request.system.as_deref().filter(|s| !s.trim().is_empty()) {
        body["system"] = json!([{
            "type": "text",
            "text": system,
            "cache_control": {"type": "ephemeral"},
        }]);
    }
    body["messages"] = request
        .messages
        .iter()
        .map(|message| {
            json!({
                "role": match message.role {
                    Role::User => "user",
                    Role::Assistant => "assistant",
                },
                "content": message.content,
            })
        })
        .collect();
    body["stream"] = json!(true);
    body
}

/// Reads the events of the stream: the text deltas, the reason of the stop and the tokens.
#[derive(Default)]
pub struct Parser {
    had_text: bool,
    stop: Option<String>,
    input_tokens: u64,
    output_tokens: u64,
}

impl LineParser for Parser {
    fn line(&mut self, line: &str) -> Vec<Event> {
        let Some(json) = sse_data(line).and_then(|data| serde_json::from_str::<Value>(data).ok())
        else {
            return Vec::new();
        };
        match json.get("type").and_then(Value::as_str).unwrap_or_default() {
            "message_start" => {
                // The tokens read from the cache and written to it are input too.
                self.input_tokens = count(&json, "/message/usage/input_tokens")
                    + count(&json, "/message/usage/cache_read_input_tokens")
                    + count(&json, "/message/usage/cache_creation_input_tokens");
                self.output_tokens = count(&json, "/message/usage/output_tokens");
                Vec::new()
            }
            "content_block_delta" => {
                let delta = &json["delta"];
                // Only the text: thinking and the other deltas are not shown.
                match (delta["type"].as_str(), delta["text"].as_str()) {
                    (Some("text_delta"), Some(text)) if !text.is_empty() => {
                        self.had_text = true;
                        vec![Event::Text(text.to_string())]
                    }
                    _ => Vec::new(),
                }
            }
            "message_delta" => {
                if let Some(stop) = json.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    self.stop = Some(stop.to_string());
                }
                if let Some(output) = json.pointer("/usage/output_tokens").and_then(Value::as_u64) {
                    self.output_tokens = output;
                }
                if let Some(input) = json.pointer("/usage/input_tokens").and_then(Value::as_u64)
                    && input > self.input_tokens
                {
                    self.input_tokens = input;
                }
                Vec::new()
            }
            "message_stop" => {
                let mut events = Vec::new();
                if self.stop.as_deref() == Some("refusal") {
                    events.push(Event::Text(super::refusal_text(self.had_text)));
                }
                events.push(Event::Done {
                    stop: self.stop.clone(),
                    input_tokens: self.input_tokens,
                    output_tokens: self.output_tokens,
                });
                events
            }
            "error" => {
                let message = super::error_message(&json)
                    .unwrap_or_else(|| tr!("ai.unknown_error").to_string());
                vec![Event::Error(message)]
            }
            // `ping`, `content_block_start`, `content_block_stop`.
            _ => Vec::new(),
        }
    }

    fn end(&mut self) -> Vec<Event> {
        if self.stop.as_deref() == Some("refusal") {
            let refusal = Event::Text(super::refusal_text(self.had_text));
            let mut events = vec![refusal];
            events.extend(super::unfinished(
                true,
                self.stop.clone(),
                self.input_tokens,
                self.output_tokens,
            ));
            return events;
        }
        super::unfinished(
            self.had_text,
            self.stop.clone(),
            self.input_tokens,
            self.output_tokens,
        )
    }
}

/// The ids of a page of `GET /v1/models`.
pub fn model_ids(json: &Value) -> Vec<String> {
    super::data_ids(json)
}

impl Anthropic {
    fn headers(&self) -> Vec<(&'static str, String)> {
        let mut headers = vec![("anthropic-version", VERSION.to_string())];
        if let Some(key) = &self.key {
            headers.push(("x-api-key", key.clone()));
        }
        headers
    }
}

impl Provider for Anthropic {
    fn chat(&self, request: &ChatRequest, cancelled: &AtomicBool, sink: &mut dyn FnMut(Event)) {
        let body = body(request);
        Call {
            url: format!("{}/v1/messages", self.base),
            headers: self.headers(),
            body: Some(&body),
            key: self.key.as_deref(),
        }
        .stream(&mut Parser::default(), cancelled, sink);
    }

    fn models(&self) -> Result<Vec<String>, String> {
        let json = Call {
            url: format!("{}/v1/models?limit=1000", self.base),
            headers: self.headers(),
            body: None,
            key: self.key.as_deref(),
        }
        .json()?;
        Ok(model_ids(&json))
    }

    fn complete(
        &self,
        model: &str,
        prefix: &str,
        suffix: &str,
        language: &str,
    ) -> Result<String, String> {
        super::complete_by_chat(self, model, prefix, suffix, language)
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/providers/anthropic_tests.rs"]
mod tests;
