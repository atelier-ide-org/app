//! The conversations and the answer being streamed, without the interface: sending a message,
//! taking the pieces of the answer each frame, stopping it, regenerating it, taking the last
//! message back to edit it. The request runs through a [`Spawner`], `ai::spawn_chat` in the IDE
//! and a fake provider in the tests.

use super::store::{Conversation, Store, Turn, Usage};
use crate::features::ai::{self, ChatRequest, Event, ProviderConfig, Role};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{Receiver, TryRecvError},
};

/// The most tokens of an answer of the chat.
pub const MAX_TOKENS: u32 = 8192;

/// Starts a request: its events, and the flag that cancels it.
pub type Spawner = fn(&ProviderConfig, ChatRequest) -> (Receiver<Event>, Arc<AtomicBool>);

/// The answer being streamed into the last turn of a conversation.
pub struct Stream {
    pub conversation: u64,
    events: Receiver<Event>,
    cancel: Arc<AtomicBool>,
}

/// What a frame took from the stream.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Polled {
    /// The text of a conversation changed.
    pub changed: bool,
    /// The answer ended (done, failed or cut): the conversations are worth saving.
    pub finished: bool,
}

/// The provider and model of a conversation: the ones it was given when that provider is still
/// set up, else those of Settings for the chat. A provider without the model asked for takes
/// the model of Settings when it is the same provider, else its first model.
pub fn resolve(
    provider: Option<&str>,
    model: Option<&str>,
    providers: &[ProviderConfig],
    default: Option<(ProviderConfig, String)>,
) -> Option<(ProviderConfig, String)> {
    let chosen = provider.and_then(|id| providers.iter().find(|p| p.id == id));
    let Some(config) = chosen else {
        return default;
    };
    let model = model
        .map(str::to_string)
        .filter(|m| !m.is_empty())
        .or_else(|| {
            default
                .as_ref()
                .filter(|(d, _)| d.id == config.id)
                .map(|(_, m)| m.clone())
        })
        .or_else(|| config.models.first().cloned());
    match model {
        Some(model) => Some((config.clone(), model)),
        None => default,
    }
}

/// The request of a conversation as it is: its messages after `system`.
pub fn request(conversation: &Conversation, model: &str, system: String) -> ChatRequest {
    ChatRequest {
        model: model.to_string(),
        system: Some(system),
        messages: conversation.messages(),
        max_tokens: MAX_TOKENS,
    }
}

pub struct Session {
    pub store: Store,
    pub stream: Option<Stream>,
    spawner: Spawner,
}

impl Default for Session {
    fn default() -> Self {
        Self::new(ai::spawn_chat)
    }
}

impl Session {
    pub fn new(spawner: Spawner) -> Self {
        Self {
            store: Store::default(),
            stream: None,
            spawner,
        }
    }

    pub fn streaming(&self) -> bool {
        self.stream.is_some()
    }

    /// Whether `id` is the conversation being answered.
    pub fn streaming_in(&self, id: u64) -> bool {
        self.stream.as_ref().is_some_and(|s| s.conversation == id)
    }

    /// Sends `text` in the conversation shown (a new one when there is none), and asks for the
    /// answer. A conversation without a title takes one from it.
    pub fn send(&mut self, text: &str, system: String, config: &ProviderConfig, model: &str) {
        if self.streaming() {
            return;
        }
        if self.store.active().is_none() {
            self.store.create(None, None);
        }
        let Some(conversation) = self.store.active_mut() else {
            return;
        };
        if conversation.title.is_empty() {
            conversation.title = super::store::title_from(text);
        }
        conversation.turns.push(Turn::user(text));
        self.start(system, config, model);
    }

    /// Asks for the answer to the conversation shown, in a new turn of the assistant.
    fn start(&mut self, system: String, config: &ProviderConfig, model: &str) {
        let Some(conversation) = self.store.active_mut() else {
            return;
        };
        let request = request(conversation, model, system);
        let id = conversation.id;
        conversation.turns.push(Turn::assistant(""));
        conversation.usage = None;
        let (events, cancel) = (self.spawner)(config, request);
        self.stream = Some(Stream {
            conversation: id,
            events,
            cancel,
        });
    }

    /// Takes what came of the answer since the last frame.
    pub fn poll(&mut self) -> Polled {
        let mut polled = Polled::default();
        let Some(stream) = &self.stream else {
            return polled;
        };
        let id = stream.conversation;
        let mut end: Option<Option<Event>> = None;
        let mut text = String::new();
        loop {
            match stream.events.try_recv() {
                Ok(Event::Text(piece)) => text.push_str(&piece),
                Ok(event) => {
                    end = Some(Some(event));
                    break;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    end = Some(None);
                    break;
                }
            }
        }
        let Some(conversation) = self.store.get_mut(id) else {
            // The conversation was deleted: its answer goes nowhere.
            stream.cancel.store(true, Ordering::Relaxed);
            self.stream = None;
            polled.finished = true;
            return polled;
        };
        if !text.is_empty() {
            match conversation.turns.last_mut() {
                Some(turn) if turn.role == Role::Assistant && !turn.error => {
                    turn.content.push_str(&text)
                }
                _ => conversation.turns.push(Turn::assistant(text)),
            }
            polled.changed = true;
        }
        let Some(end) = end else {
            return polled;
        };
        match end {
            Some(Event::Done {
                input_tokens,
                output_tokens,
                ..
            }) => {
                conversation.usage = Some(Usage {
                    input: input_tokens,
                    output: output_tokens,
                });
                drop_empty_answer(conversation);
            }
            Some(Event::Error(message)) => {
                drop_empty_answer(conversation);
                conversation.turns.push(Turn::error(message));
            }
            // Cancelled, or the thread went away without a word.
            Some(Event::Text(_)) | None => drop_empty_answer(conversation),
        }
        self.stream = None;
        polled.changed = true;
        polled.finished = true;
        polled
    }

    /// Stops the answer: what came of it stays.
    pub fn stop(&mut self) {
        let Some(stream) = self.stream.take() else {
            return;
        };
        stream.cancel.store(true, Ordering::Relaxed);
        if let Some(conversation) = self.store.get_mut(stream.conversation) {
            drop_empty_answer(conversation);
        }
    }

    /// Asks again for the last answer of the conversation shown (Regenerate, Retry): the answer
    /// and errors after the last message of the user go.
    pub fn regenerate(&mut self, system: String, config: &ProviderConfig, model: &str) -> bool {
        if self.streaming() {
            return false;
        }
        let Some(conversation) = self.store.active_mut() else {
            return false;
        };
        while conversation
            .turns
            .last()
            .is_some_and(|t| t.role == Role::Assistant)
        {
            conversation.turns.pop();
        }
        if conversation.turns.is_empty() {
            return false;
        }
        self.start(system, config, model);
        true
    }

    /// Takes back the last message of the user of the conversation shown, and what came after
    /// it, to edit and send it again: its text.
    pub fn edit_last(&mut self) -> Option<String> {
        if self.streaming() {
            return None;
        }
        let conversation = self.store.active_mut()?;
        let index = conversation
            .turns
            .iter()
            .rposition(|t| t.role == Role::User)?;
        let text = conversation.turns[index].content.clone();
        conversation.turns.truncate(index);
        conversation.usage = None;
        Some(text)
    }

    /// Deletes a conversation, stopping its answer.
    pub fn delete(&mut self, id: u64) {
        if self.streaming_in(id) {
            self.stop();
        }
        self.store.delete(id);
    }
}

/// An answer that never got a word is taken off.
fn drop_empty_answer(conversation: &mut Conversation) {
    if conversation
        .turns
        .last()
        .is_some_and(|t| t.role == Role::Assistant && !t.error && t.content.is_empty())
    {
        conversation.turns.pop();
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/chat/session_tests.rs"]
mod tests;
