//! OpenAI and the servers that speak its Chat Completions API (OpenRouter, Groq, DeepSeek, LM
//! Studio, vLLM…): `POST {base}/chat/completions`, streamed as server-sent events until
//! `data: [DONE]`. Mistral's chat is the same API ([`Dialect::MISTRAL`]).

use super::{Call, LineParser, count, sse_data};
use crate::features::ai::{ChatRequest, Event, Provider, Role};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

/// What differs between the servers of this API.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dialect {
    /// The field of the most tokens of the answer: OpenAI's models want
    /// `max_completion_tokens`, the other servers know `max_tokens`.
    pub max_tokens_field: &'static str,
    /// `stream_options.include_usage`, for the tokens in the last event.
    pub usage_option: bool,
}

impl Dialect {
    pub const OPENAI: Dialect = Dialect {
        max_tokens_field: "max_completion_tokens",
        usage_option: true,
    };
    pub const COMPATIBLE: Dialect = Dialect {
        max_tokens_field: "max_tokens",
        usage_option: true,
    };
    /// Mistral gives the tokens without being asked, and refuses the fields it does not know.
    pub const MISTRAL: Dialect = Dialect {
        max_tokens_field: "max_tokens",
        usage_option: false,
    };
}

pub struct OpenAi {
    pub base: String,
    pub key: Option<String>,
    pub dialect: Dialect,
}

/// The messages of a request: the instructions as a `system` message first.
pub fn messages(request: &ChatRequest) -> Vec<Value> {
    let system = request
        .system
        .as_deref()
        .filter(|s| !s.trim().is_empty())
        .map(|system| json!({"role": "system", "content": system}));
    system
        .into_iter()
        .chain(request.messages.iter().map(|message| {
            json!({
                "role": match message.role {
                    Role::User => "user",
                    Role::Assistant => "assistant",
                },
                "content": message.content,
            })
        }))
        .collect()
}

/// The body of a streamed request.
pub fn body(request: &ChatRequest, dialect: Dialect) -> Value {
    let mut body = json!({
        "model": request.model,
        "messages": messages(request),
    });
    body[dialect.max_tokens_field] = json!(request.max_tokens);
    body["stream"] = json!(true);
    if dialect.usage_option {
        body["stream_options"] = json!({"include_usage": true});
    }
    body
}

/// Reads the chunks of the stream.
#[derive(Default)]
pub struct Parser {
    had_text: bool,
    stop: Option<String>,
    input_tokens: u64,
    output_tokens: u64,
}

impl LineParser for Parser {
    fn line(&mut self, line: &str) -> Vec<Event> {
        let Some(data) = sse_data(line) else {
            return Vec::new();
        };
        if data == "[DONE]" {
            return self.finish();
        }
        let Ok(json) = serde_json::from_str::<Value>(data) else {
            return Vec::new();
        };
        if json.get("error").is_some() {
            let message =
                super::error_message(&json).unwrap_or_else(|| tr!("ai.unknown_error").to_string());
            return vec![Event::Error(message)];
        }
        if json.get("usage").is_some_and(Value::is_object) {
            self.input_tokens = count(&json, "/usage/prompt_tokens");
            self.output_tokens = count(&json, "/usage/completion_tokens");
        }
        let mut events = Vec::new();
        let Some(choice) = json.pointer("/choices/0") else {
            return events;
        };
        for field in ["content", "refusal"] {
            if let Some(text) = choice
                .pointer(&format!("/delta/{field}"))
                .and_then(Value::as_str)
                .filter(|t| !t.is_empty())
            {
                self.had_text = true;
                events.push(Event::Text(text.to_string()));
            }
        }
        if let Some(stop) = choice.get("finish_reason").and_then(Value::as_str) {
            self.stop = Some(stop.to_string());
            if stop == "content_filter" {
                events.push(Event::Text(super::refusal_text(self.had_text)));
                self.had_text = true;
            }
        }
        events
    }

    fn end(&mut self) -> Vec<Event> {
        super::unfinished(
            self.had_text,
            self.stop.clone(),
            self.input_tokens,
            self.output_tokens,
        )
    }
}

impl Parser {
    fn finish(&mut self) -> Vec<Event> {
        vec![Event::Done {
            stop: self.stop.clone(),
            input_tokens: self.input_tokens,
            output_tokens: self.output_tokens,
        }]
    }
}

impl OpenAi {
    pub fn headers(&self) -> Vec<(&'static str, String)> {
        match self.key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
            Some(key) => vec![("authorization", format!("Bearer {key}"))],
            None => Vec::new(),
        }
    }
}

impl Provider for OpenAi {
    fn chat(&self, request: &ChatRequest, cancelled: &AtomicBool, sink: &mut dyn FnMut(Event)) {
        let body = body(request, self.dialect);
        Call {
            url: format!("{}/chat/completions", self.base),
            headers: self.headers(),
            body: Some(&body),
            key: self.key.as_deref(),
        }
        .stream(&mut Parser::default(), cancelled, sink);
    }

    fn models(&self) -> Result<Vec<String>, String> {
        let json = Call {
            url: format!("{}/models", self.base),
            headers: self.headers(),
            body: None,
            key: self.key.as_deref(),
        }
        .json()?;
        Ok(super::data_ids(&json))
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
#[path = "../../../../test/features/ai/providers/openai_tests.rs"]
mod tests;
