//! The API keys of the providers, in the credential store of the system (the Credential
//! Manager on Windows, the Keychain on macOS, the Secret Service on Linux) under the service
//! `atelier-ide` and the id of the provider. When none is saved, the environment variable of
//! the kind is read (`ANTHROPIC_API_KEY`…). A key is never written to the settings, their
//! export, the logs nor a message.

use super::ProviderKind;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

/// The service the keys are saved under.
pub const SERVICE: &str = "atelier-ide";

/// The keys read from the store, by provider id: the store is asked once per key.
static CACHE: LazyLock<Mutex<HashMap<String, Option<String>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// The key saved for the provider `id`; None when there is none or no store. The tests never
/// touch the store of the machine.
pub fn stored(id: &str) -> Option<String> {
    if cfg!(test) {
        return None;
    }
    if let Some(known) = CACHE.lock().ok().and_then(|c| c.get(id).cloned()) {
        return known;
    }
    let key = keyring::Entry::new(SERVICE, id)
        .and_then(|entry| entry.get_password())
        .ok()
        .filter(|key| !key.trim().is_empty());
    if let Ok(mut cache) = CACHE.lock() {
        cache.insert(id.to_string(), key.clone());
    }
    key
}

/// Saves the key of the provider `id`, or removes it with None or an empty one.
pub fn set(id: &str, key: Option<&str>) -> Result<(), String> {
    let key = key.map(str::trim).filter(|k| !k.is_empty());
    if !cfg!(test) {
        let entry = keyring::Entry::new(SERVICE, id).map_err(|e| e.to_string())?;
        let done = match key {
            Some(key) => entry.set_password(key),
            None => match entry.delete_credential() {
                Err(keyring::Error::NoEntry) => Ok(()),
                other => other,
            },
        };
        // The message of the store does not hold the key.
        done.map_err(|e| trf!("ai.key_not_saved", error = e))?;
    }
    if let Ok(mut cache) = CACHE.lock() {
        cache.insert(id.to_string(), key.map(str::to_string));
    }
    Ok(())
}

/// The key of a provider of `kind`: the saved one, else the environment variable of the kind,
/// read through `env`.
pub fn resolve(
    kind: Option<ProviderKind>,
    stored: Option<String>,
    env: &dyn Fn(&str) -> Option<String>,
) -> Option<String> {
    stored.filter(|k| !k.trim().is_empty()).or_else(|| {
        kind.and_then(ProviderKind::env_var)
            .and_then(env)
            .map(|k| k.trim().to_string())
            .filter(|k| !k.is_empty())
    })
}

/// The environment variable `name` of the process.
pub fn env(name: &str) -> Option<String> {
    std::env::var(name).ok()
}

#[cfg(test)]
#[path = "../../../test/features/ai/keys_tests.rs"]
mod tests;
