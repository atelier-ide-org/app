//! The settings of the assistant (Settings > Tools > AI Assistant), kept under `ai` in the
//! `settings.json` of the IDE: whether it is on, the providers, and the provider and model of
//! each use. The keys are not there: they are in the credential store ([`super::keys`]).
//!
//! The window publishes its settings at each frame ([`publish`]); [`current`] reads them,
//! cheaply, from any thread. Before a window publishes them they are read from the file.

pub mod page;

use super::{ProviderConfig, ProviderKind, Use};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

/// The provider and model chosen for a use.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// The id of the provider.
    pub provider: String,
    /// The model; empty for the default model of the provider's kind for the use.
    pub model: String,
}

/// The settings of the assistant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// The master switch: off until the user sets up a provider.
    pub enabled: bool,
    /// The providers, in the order the user added them.
    pub providers: Vec<ProviderConfig>,
    pub chat: Option<Choice>,
    pub completion: Option<Choice>,
    pub commit_message: Option<Choice>,
    pub actions: Option<Choice>,
    /// The inline completion shows suggestions as one types.
    pub inline_completion: bool,
    /// How long typing pauses before a completion is asked, in milliseconds.
    pub completion_delay_ms: u64,
}

/// The pause before a completion when the user did not change it.
pub const DEFAULT_DELAY_MS: u64 = 400;

impl Default for Settings {
    fn default() -> Self {
        Self {
            enabled: false,
            providers: Vec::new(),
            chat: None,
            completion: None,
            commit_message: None,
            actions: None,
            inline_completion: true,
            completion_delay_ms: DEFAULT_DELAY_MS,
        }
    }
}

impl Use {
    /// Every use, in the order of the settings page.
    pub const ALL: [Use; 4] = [Use::Chat, Use::Completion, Use::CommitMessage, Use::Actions];

    /// Its name in the interface.
    pub fn label(self) -> &'static str {
        match self {
            Use::Chat => tr!("ai.use_chat"),
            Use::Completion => tr!("ai.use_completion"),
            Use::CommitMessage => tr!("ai.use_commit_message"),
            Use::Actions => tr!("ai.use_actions"),
        }
    }
}

impl Settings {
    /// The choice of the user for `what`, if any.
    pub fn choice(&self, what: Use) -> Option<&Choice> {
        match what {
            Use::Chat => self.chat.as_ref(),
            Use::Completion => self.completion.as_ref(),
            Use::CommitMessage => self.commit_message.as_ref(),
            Use::Actions => self.actions.as_ref(),
        }
    }

    pub fn choice_mut(&mut self, what: Use) -> &mut Option<Choice> {
        match what {
            Use::Chat => &mut self.chat,
            Use::Completion => &mut self.completion,
            Use::CommitMessage => &mut self.commit_message,
            Use::Actions => &mut self.actions,
        }
    }

    /// The provider of id `id`.
    pub fn provider(&self, id: &str) -> Option<&ProviderConfig> {
        self.providers.iter().find(|p| p.id == id)
    }

    /// Whether the assistant is on and has a provider.
    pub fn enabled(&self) -> bool {
        self.enabled && !self.providers.is_empty()
    }

    /// The provider and model for `what`: the user's choice; for the commit messages and the
    /// actions without one, the chat's; for the completion without one, the chat's provider
    /// with the completion model of its kind. None when the assistant is off, the inline
    /// completion is off (for [`Use::Completion`]), or nothing is chosen.
    pub fn resolve(&self, what: Use) -> Option<(ProviderConfig, String)> {
        if !self.enabled() || (what == Use::Completion && !self.inline_completion) {
            return None;
        }
        let (choice, borrowed) = match self.choice(what).filter(|c| !c.provider.is_empty()) {
            Some(choice) => (choice, false),
            None => (self.chat.as_ref().filter(|c| !c.provider.is_empty())?, true),
        };
        let config = self.provider(&choice.provider)?;
        let model = match (choice.model.trim(), borrowed && what == Use::Completion) {
            // The chat model of the provider is not the one to complete code with.
            (model, true) => match config.kind.default_model(what) {
                "" => model,
                default => default,
            },
            ("", false) => config.kind.default_model(what),
            (model, false) => model,
        };
        (!model.is_empty()).then(|| (config.clone(), model.to_string()))
    }

    /// A new id for a provider of `kind`, unique among the providers.
    pub fn new_id(&self, kind: ProviderKind) -> String {
        let stem = kind.id_stem();
        (1..)
            .map(|n| match n {
                1 => stem.to_string(),
                n => format!("{stem}-{n}"),
            })
            .find(|id| self.provider(id).is_none())
            .unwrap_or_else(|| stem.to_string())
    }

    /// Adds a provider of `kind`, with its kind's name and address, and returns its id. The
    /// first provider turns the assistant on, and is chosen for the chat.
    pub fn add(&mut self, kind: ProviderKind) -> String {
        let id = self.new_id(kind);
        let same = self.providers.iter().filter(|p| p.kind == kind).count();
        let name = match same {
            0 => kind.label().to_string(),
            n => format!("{} {}", kind.label(), n + 1),
        };
        self.providers.push(ProviderConfig {
            id: id.clone(),
            kind,
            name,
            base_url: None,
            models: Vec::new(),
        });
        if self.providers.len() == 1 {
            self.enabled = true;
            if self.chat.is_none() {
                self.chat = Some(Choice {
                    provider: id.clone(),
                    model: String::new(),
                });
            }
        }
        id
    }

    /// Removes the provider `id`, and the choices that named it.
    pub fn remove(&mut self, id: &str) {
        self.providers.retain(|p| p.id != id);
        for what in Use::ALL {
            let choice = self.choice_mut(what);
            if choice.as_ref().is_some_and(|c| c.provider == id) {
                *choice = None;
            }
        }
    }
}

/// The models offered for `config`: the ones the user ticked, else the suggested ones of its
/// kind.
pub fn models_for(config: &ProviderConfig) -> Vec<String> {
    match config.models.is_empty() {
        false => config.models.clone(),
        true => config
            .kind
            .suggested_models()
            .iter()
            .map(|m| m.to_string())
            .collect(),
    }
}

/// The settings of the assistant in the JSON of the settings of the IDE (its `ai` key);
/// the defaults when there are none or they cannot be read.
pub fn from_settings_json(settings: &serde_json::Value) -> Settings {
    settings
        .get("ai")
        .and_then(|ai| serde_json::from_value(ai.clone()).ok())
        .unwrap_or_default()
}

static CURRENT: RwLock<Option<Arc<Settings>>> = RwLock::new(None);

/// The settings of the assistant, as the window last published them.
pub fn current() -> Arc<Settings> {
    if let Some(current) = CURRENT.read().ok().and_then(|c| c.clone()) {
        return current;
    }
    let loaded = match cfg!(test) {
        true => Settings::default(),
        false => std::fs::read_to_string(crate::cli::data_dir().join("settings.json"))
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .map(|json| from_settings_json(&json))
            .unwrap_or_default(),
    };
    let loaded = Arc::new(loaded);
    if let Ok(mut current) = CURRENT.write() {
        *current = Some(loaded.clone());
    }
    loaded
}

/// Makes `settings` the current ones; nothing is copied when they did not change.
pub fn publish(settings: &Settings) {
    let same = CURRENT
        .read()
        .ok()
        .is_some_and(|c| c.as_deref() == Some(settings));
    if !same && let Ok(mut current) = CURRENT.write() {
        *current = Some(Arc::new(settings.clone()));
    }
}

/// The keys typed in the settings page and not applied yet, by provider id; an empty one
/// removes the saved key. Its `Debug` does not show them.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PendingKeys(pub BTreeMap<String, String>);

impl std::fmt::Debug for PendingKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

/// What the settings page edits: the settings, and the keys typed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub settings: Settings,
    pub keys: PendingKeys,
}

impl Draft {
    pub fn of(settings: &Settings) -> Self {
        Self {
            settings: settings.clone(),
            keys: PendingKeys::default(),
        }
    }
}

/// Saves in the credential store the keys typed in `draft`, removes the keys of the providers
/// that `previous` had and `draft` no longer has, and forgets the typed keys. Returns the first
/// error of the store.
pub fn apply_keys(draft: &mut Draft, previous: &Settings) -> Result<(), String> {
    let mut first = None;
    let mut keep = |result: Result<(), String>| {
        if let Err(e) = result
            && first.is_none()
        {
            first = Some(e);
        }
    };
    for (id, key) in std::mem::take(&mut draft.keys.0) {
        if draft.settings.provider(&id).is_some() {
            keep(super::keys::set(&id, Some(&key)));
        }
    }
    for gone in previous
        .providers
        .iter()
        .filter(|p| draft.settings.provider(&p.id).is_none())
    {
        keep(super::keys::set(&gone.id, None));
    }
    match first {
        Some(error) => Err(error),
        None => Ok(()),
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/settings/mod_tests.rs"]
mod tests;
