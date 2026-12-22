//! Google Gemini: `POST /v1beta/models/{model}:streamGenerateContent?alt=sse`, the key in the
//! `x-goog-api-key` header (never in the address). The roles are `user` and `model`.

use super::{Call, LineParser, count, sse_data};
use crate::features::ai::{ChatRequest, Event, Provider, Role};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

pub struct Gemini {
    pub base: String,
    pub key: Option<String>,
}

/// The body of a request.
pub fn body(request: &ChatRequest) -> Value {
    let contents: Vec<Value> = request
        .messages
        .iter()
        .map(|message| {
            json!({
                "role": match message.role {
                    Role::User => "user",
                    Role::Assistant => "model",
                },
                "parts": [{"text": message.content}],
            })
        })
        .collect();
    let mut body = json!({"contents": contents});
    if let Some(system) = request.system.as_deref().filter(|s| !s.trim().is_empty()) {
        body["systemInstruction"] = json!({"parts": [{"text": system}]});
    }
    body["generationConfig"] = json!({"maxOutputTokens": request.max_tokens});
    body
}

/// The address of the streamed request for `model` (`gemini-2.5-pro` or `models/gemini-2.5-pro`).
pub fn stream_url(base: &str, model: &str) -> String {
    let model = model.strip_prefix("models/").unwrap_or(model);
    format!("{base}/v1beta/models/{model}:streamGenerateContent?alt=sse")
}

/// Reads the events of the stream: each one a whole answer object with the new text.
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
        if json.get("error").is_some() {
            let message =
                super::error_message(&json).unwrap_or_else(|| tr!("ai.unknown_error").to_string());
            return vec![Event::Error(message)];
        }
        if json.get("usageMetadata").is_some() {
            self.input_tokens = count(&json, "/usageMetadata/promptTokenCount");
            self.output_tokens = count(&json, "/usageMetadata/candidatesTokenCount")
                + count(&json, "/usageMetadata/thoughtsTokenCount");
        }
        let mut events = Vec::new();
        // The prompt itself was blocked: no candidate at all.
        if let Some(reason) = json
            .pointer("/promptFeedback/blockReason")
            .and_then(Value::as_str)
        {
            events.push(Event::Text(super::refusal_text(self.had_text)));
            events.push(Event::Done {
                stop: Some(reason.to_string()),
                input_tokens: self.input_tokens,
                output_tokens: self.output_tokens,
            });
            return events;
        }
        let parts = json
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array);
        for part in parts.into_iter().flatten() {
            // The summaries of the thinking are not the answer.
            if part.get("thought").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            if let Some(text) = part.get("text").and_then(Value::as_str)
                && !text.is_empty()
            {
                self.had_text = true;
                events.push(Event::Text(text.to_string()));
            }
        }
        if let Some(reason) = json
            .pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
        {
            self.stop = Some(reason.to_string());
            if matches!(
                reason,
                "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII"
            ) {
                events.push(Event::Text(super::refusal_text(self.had_text)));
                self.had_text = true;
            }
        }
        events
    }

    /// Gemini says nothing after its last event: the stream ends there.
    fn end(&mut self) -> Vec<Event> {
        super::unfinished(
            self.had_text,
            self.stop.clone(),
            self.input_tokens,
            self.output_tokens,
        )
    }
}

/// The models of `GET /v1beta/models` that answer `generateContent`, without `models/`.
pub fn model_ids(json: &Value) -> Vec<String> {
    let mut ids: Vec<String> = json
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|model| {
            model
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .is_some_and(|methods| methods.iter().any(|m| m == "generateContent"))
        })
        .filter_map(|model| model.get("name").and_then(Value::as_str))
        .map(|name| name.strip_prefix("models/").unwrap_or(name).to_string())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

impl Gemini {
    fn headers(&self) -> Vec<(&'static str, String)> {
        match &self.key {
            Some(key) => vec![("x-goog-api-key", key.clone())],
            None => Vec::new(),
        }
    }
}

impl Provider for Gemini {
    fn chat(&self, request: &ChatRequest, cancelled: &AtomicBool, sink: &mut dyn FnMut(Event)) {
        let body = body(request);
        Call {
            url: stream_url(&self.base, &request.model),
            headers: self.headers(),
            body: Some(&body),
            key: self.key.as_deref(),
        }
        .stream(&mut Parser::default(), cancelled, sink);
    }

    fn models(&self) -> Result<Vec<String>, String> {
        let json = Call {
            url: format!("{}/v1beta/models?pageSize=1000", self.base),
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
#[path = "../../../../test/features/ai/providers/gemini_tests.rs"]
mod tests;
