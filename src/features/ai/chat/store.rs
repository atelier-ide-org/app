//! The conversations of the AI Assistant window, kept per project in the data folder of the IDE
//! (`ai_chats/<hash of the project>.json`) and restored when the project opens again.

use crate::features::ai::{Message, Role};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The most characters of a title made from the first message.
const TITLE_LENGTH: usize = 60;

/// A message of a conversation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turn {
    pub role: Role,
    pub content: String,
    /// The request failed: the content is the error, shown and never sent back.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub error: bool,
}

impl Turn {
    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
            error: false,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            error: false,
        }
    }

    pub fn error(content: impl Into<String>) -> Self {
        Self {
            role: Role::Assistant,
            content: content.into(),
            error: true,
        }
    }
}

/// The tokens of an answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Conversation {
    pub id: u64,
    pub title: String,
    /// The provider and model the user chose for it; None: those of Settings for the chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(default)]
    pub turns: Vec<Turn>,
    /// The tokens of its last answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
}

impl Conversation {
    /// The messages sent to the model: the errors left out.
    pub fn messages(&self) -> Vec<Message> {
        self.turns
            .iter()
            .filter(|t| !t.error)
            .map(|t| Message {
                role: t.role,
                content: t.content.clone(),
            })
            .collect()
    }
}

/// The title of a conversation, from its first message: its first line, cut.
pub fn title_from(message: &str) -> String {
    let line = message
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with("```"))
        .unwrap_or("");
    match line.char_indices().nth(TITLE_LENGTH) {
        Some((at, _)) => format!("{}…", line[..at].trim_end()),
        None => line.to_string(),
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Store {
    /// The most recent first.
    #[serde(default)]
    pub conversations: Vec<Conversation>,
    /// The conversation shown.
    #[serde(default)]
    pub active: Option<u64>,
}

impl Store {
    /// The file of the conversations of the project `root`, under the data folder `base`.
    pub fn file(base: &Path, root: &Path) -> PathBuf {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in root.to_string_lossy().bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        base.join("ai_chats").join(format!("{hash:016x}.json"))
    }

    /// The conversations kept in `file`; none when it is missing or unreadable.
    pub fn load(file: &Path) -> Self {
        let mut store: Store = std::fs::read_to_string(file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        if store
            .active
            .is_some_and(|id| !store.conversations.iter().any(|c| c.id == id))
        {
            store.active = store.conversations.first().map(|c| c.id);
        }
        store
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let temporary = file.with_extension("json.tmp");
        std::fs::write(&temporary, text)?;
        std::fs::rename(&temporary, file)
    }

    /// A new empty conversation, first and shown: its id.
    pub fn create(&mut self, provider: Option<String>, model: Option<String>) -> u64 {
        let id = self.conversations.iter().map(|c| c.id).max().unwrap_or(0) + 1;
        self.conversations.insert(
            0,
            Conversation {
                id,
                title: String::new(),
                provider,
                model,
                turns: Vec::new(),
                usage: None,
            },
        );
        self.active = Some(id);
        id
    }

    pub fn get(&self, id: u64) -> Option<&Conversation> {
        self.conversations.iter().find(|c| c.id == id)
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Conversation> {
        self.conversations.iter_mut().find(|c| c.id == id)
    }

    pub fn active(&self) -> Option<&Conversation> {
        self.get(self.active?)
    }

    pub fn active_mut(&mut self) -> Option<&mut Conversation> {
        let id = self.active?;
        self.get_mut(id)
    }

    pub fn rename(&mut self, id: u64, title: &str) {
        if let Some(c) = self.get_mut(id) {
            c.title = title.trim().to_string();
        }
    }

    /// Removes a conversation; the next one is shown if it was.
    pub fn delete(&mut self, id: u64) {
        let Some(index) = self.conversations.iter().position(|c| c.id == id) else {
            return;
        };
        self.conversations.remove(index);
        if self.active == Some(id) {
            self.active = self
                .conversations
                .get(index)
                .or_else(|| self.conversations.last())
                .map(|c| c.id);
        }
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/chat/store_tests.rs"]
mod tests;
