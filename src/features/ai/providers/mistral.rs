//! Mistral: its chat is OpenAI's API ([`super::openai`]); the completion goes through its
//! fill-in-the-middle endpoint, `POST /v1/fim/completions`, with a Codestral model.

use super::Call;
use super::openai::{Dialect, OpenAi};
use crate::features::ai::{ChatRequest, Event, Provider};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;

/// The model of the fill-in-the-middle when the one chosen cannot do it.
pub const FIM_MODEL: &str = "codestral-latest";

pub struct Mistral {
    pub chat: OpenAi,
}

impl Mistral {
    pub fn new(base: String, key: Option<String>) -> Self {
        Self {
            chat: OpenAi {
                base,
                key,
                dialect: Dialect::MISTRAL,
            },
        }
    }
}

/// Whether `model` answers on the fill-in-the-middle endpoint: the Codestral models.
pub fn fills_in_the_middle(model: &str) -> bool {
    model.to_ascii_lowercase().contains("codestral")
}

/// The body of a fill-in-the-middle request.
pub fn fim_body(model: &str, prefix: &str, suffix: &str) -> Value {
    let (prefix, suffix) = super::completion_context(prefix, suffix);
    json!({
        "model": model,
        "prompt": prefix,
        "suffix": suffix,
        "max_tokens": super::COMPLETION_TOKENS,
    })
}

/// The code of a fill-in-the-middle answer.
pub fn fim_text(json: &Value) -> Option<String> {
    json.pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(|text| text.trim_end_matches(['\n', '\r']).to_string())
}

impl Provider for Mistral {
    fn chat(&self, request: &ChatRequest, cancelled: &AtomicBool, sink: &mut dyn FnMut(Event)) {
        self.chat.chat(request, cancelled, sink);
    }

    fn models(&self) -> Result<Vec<String>, String> {
        self.chat.models()
    }

    fn complete(
        &self,
        model: &str,
        prefix: &str,
        suffix: &str,
        language: &str,
    ) -> Result<String, String> {
        if !model.is_empty() && !fills_in_the_middle(model) {
            return super::complete_by_chat(self, model, prefix, suffix, language);
        }
        let model = match model {
            "" => FIM_MODEL,
            model => model,
        };
        let body = fim_body(model, prefix, suffix);
        let json = Call {
            url: format!("{}/fim/completions", self.chat.base),
            headers: self.chat.headers(),
            body: Some(&body),
            key: self.chat.key.as_deref(),
        }
        .json()?;
        Ok(fim_text(&json).unwrap_or_default())
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/providers/mistral_tests.rs"]
mod tests;
