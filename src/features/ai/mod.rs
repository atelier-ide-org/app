//! The AI assistant: chat, inline completion and AI actions, through any of several providers
//! (Anthropic, OpenAI, Google Gemini, Mistral, Ollama and any OpenAI-compatible server).
//!
//! This module holds the contract the rest of the IDE codes against. [`Provider`] is one way of
//! talking to a model; [`providers`] gives the providers the user set up in Settings > Tools > AI
//! Assistant and [`for_use`] the provider and model chosen for a use (chat, completion, commit
//! messages). Requests are blocking and stream their answer through a callback: callers run them
//! on a thread of their own ([`spawn_chat`]).

pub mod inline;

use std::sync::mpsc::Receiver;

/// What a provider speaks: its HTTP API.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    /// The Anthropic Messages API.
    Anthropic,
    /// The OpenAI Chat Completions API.
    OpenAi,
    /// A server with the OpenAI Chat Completions API at another address (OpenRouter, Groq,
    /// DeepSeek, LM Studio, vLLM…).
    OpenAiCompatible,
    /// The Google Gemini API.
    Gemini,
    /// The Mistral API, with its fill-in-the-middle endpoint for completion.
    Mistral,
    /// A local Ollama server.
    Ollama,
}

/// A provider as the user set it up. Its API key is not here: it is kept in the system's
/// credential store under [`ProviderConfig::id`] ([`api_key`]).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ProviderConfig {
    /// A stable id, unique among the providers.
    pub id: String,
    pub kind: ProviderKind,
    /// The name shown in the interface.
    pub name: String,
    /// The address of the API, when not the kind's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_url: Option<String>,
    /// The models the user picked from this provider, shown first in the model choosers.
    #[serde(default)]
    pub models: Vec<String>,
}

/// What the AI is used for: each use has its own provider and model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    Chat,
    Completion,
    CommitMessage,
    Actions,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

/// A chat request, the same for every provider.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatRequest {
    pub model: String,
    /// The instructions of the conversation, sent as each API wants them.
    pub system: Option<String>,
    pub messages: Vec<Message>,
    pub max_tokens: u32,
}

/// What a streaming request reports.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A piece of the answer's text.
    Text(String),
    /// The answer is complete. `stop` is the provider's reason, as it gave it.
    Done { stop: Option<String>, input_tokens: u64, output_tokens: u64 },
    /// The request failed; the text is shown to the user.
    Error(String),
}

/// One way of talking to models. Implementations are cheap to build and hold no connection.
pub trait Provider: Send + Sync {
    /// Streams the answer to `request` through `sink`, ending with [`Event::Done`] or
    /// [`Event::Error`]. `cancelled` is checked between pieces: when it turns true the request
    /// stops without a final event.
    fn chat(
        &self,
        request: &ChatRequest,
        cancelled: &std::sync::atomic::AtomicBool,
        sink: &mut dyn FnMut(Event),
    );

    /// The models the provider offers, for the model choosers.
    fn models(&self) -> Result<Vec<String>, String>;

    /// Completes the code between `prefix` and `suffix` (fill in the middle), for the inline
    /// completion. Providers without a fill-in-the-middle API answer through a chat prompt.
    fn complete(&self, model: &str, prefix: &str, suffix: &str, language: &str)
    -> Result<String, String>;
}

/// The provider for `config`, with its API key when it needs one.
pub fn provider(config: &ProviderConfig, key: Option<String>) -> Box<dyn Provider> {
    let _ = (config, key);
    todo!("the providers")
}

/// The providers the user set up, in their order.
pub fn providers() -> Vec<ProviderConfig> {
    todo!("the AI settings")
}

/// The provider and model chosen for `what`, when the assistant is set up for it.
pub fn for_use(what: Use) -> Option<(ProviderConfig, String)> {
    let _ = what;
    todo!("the AI settings")
}

/// The API key of the provider `id`, from the system's credential store.
pub fn api_key(id: &str) -> Option<String> {
    let _ = id;
    todo!("the credential store")
}

/// Runs `request` with the provider of `config` on a thread of its own. The receiver gets its
/// events; setting the returned flag cancels it.
pub fn spawn_chat(
    config: &ProviderConfig,
    request: ChatRequest,
) -> (Receiver<Event>, std::sync::Arc<std::sync::atomic::AtomicBool>) {
    let (tx, rx) = std::sync::mpsc::channel();
    let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = cancelled.clone();
    let provider = provider(config, api_key(&config.id));
    std::thread::spawn(move || {
        provider.chat(&request, &flag, &mut |event| {
            let _ = tx.send(event);
        });
    });
    (rx, cancelled)
}
