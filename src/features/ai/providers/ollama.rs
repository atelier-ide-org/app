//! A local Ollama server: `POST /api/chat` streamed as one JSON object per line, the models of
//! `GET /api/tags`, and the completion through `POST /api/generate` with a `suffix` (the code
//! models, such as qwen2.5-coder, fill in the middle). Nothing leaves the machine, and no key.

use super::{Call, LineParser, count};
use crate::features::ai::{ChatRequest, Event, Provider};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

pub struct Ollama {
    pub base: String,
}

/// The body of a streamed chat: the instructions as a `system` message.
pub fn body(request: &ChatRequest) -> Value {
    json!({
        "model": request.model,
        "messages": super::openai::messages(request),
        "stream": true,
        "options": {"num_predict": request.max_tokens},
    })
}

/// The body of a fill-in-the-middle completion.
pub fn generate_body(model: &str, prefix: &str, suffix: &str) -> Value {
    let (prefix, suffix) = super::completion_context(prefix, suffix);
    json!({
        "model": model,
        "prompt": prefix,
        "suffix": suffix,
        "stream": false,
        "options": {"num_predict": super::COMPLETION_TOKENS},
    })
}

/// Reads the lines of the stream.
#[derive(Default)]
pub struct Parser {
    had_text: bool,
}

impl LineParser for Parser {
    fn line(&mut self, line: &str) -> Vec<Event> {
        let Ok(json) = serde_json::from_str::<Value>(line.trim()) else {
            return Vec::new();
        };
        if let Some(error) = super::error_message(&json).filter(|_| json.get("error").is_some()) {
            return vec![Event::Error(error)];
        }
        let mut events = Vec::new();
        if let Some(text) = json
            .pointer("/message/content")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            self.had_text = true;
            events.push(Event::Text(text.to_string()));
        }
        if json.get("done").and_then(Value::as_bool) == Some(true) {
            events.push(Event::Done {
                stop: json
                    .get("done_reason")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                input_tokens: count(&json, "/prompt_eval_count"),
                output_tokens: count(&json, "/eval_count"),
            });
        }
        events
    }

    fn end(&mut self) -> Vec<Event> {
        super::unfinished(self.had_text, None, 0, 0)
    }
}

/// The names of `GET /api/tags`, sorted.
pub fn model_names(json: &Value) -> Vec<String> {
    let mut names: Vec<String> = json
        .get("models")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|model| model.get("name").and_then(Value::as_str))
        .map(str::to_string)
        .collect();
    names.sort();
    names
}

/// Whether Ollama said the model cannot fill in the middle.
pub fn cannot_insert(error: &str) -> bool {
    error.contains("does not support insert")
}

impl Provider for Ollama {
    fn chat(&self, request: &ChatRequest, cancelled: &AtomicBool, sink: &mut dyn FnMut(Event)) {
        let body = body(request);
        Call {
            url: format!("{}/api/chat", self.base),
            headers: Vec::new(),
            body: Some(&body),
            key: None,
        }
        .stream(&mut Parser::default(), cancelled, sink);
    }

    fn models(&self) -> Result<Vec<String>, String> {
        let json = Call {
            url: format!("{}/api/tags", self.base),
            headers: Vec::new(),
            body: None,
            key: None,
        }
        .json()?;
        Ok(model_names(&json))
    }

    fn complete(
        &self,
        model: &str,
        prefix: &str,
        suffix: &str,
        language: &str,
    ) -> Result<String, String> {
        let body = generate_body(model, prefix, suffix);
        let answer = Call {
            url: format!("{}/api/generate", self.base),
            headers: Vec::new(),
            body: Some(&body),
            key: None,
        }
        .json();
        match answer {
            Ok(json) => Ok(json
                .get("response")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .trim_end_matches(['\n', '\r'])
                .to_string()),
            // A model without fill-in-the-middle answers a chat prompt instead.
            Err(error) if cannot_insert(&error) => {
                super::complete_by_chat(self, model, prefix, suffix, language)
            }
            Err(error) => Err(error),
        }
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/providers/ollama_tests.rs"]
mod tests;
