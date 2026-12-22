//! What the debugger keeps of a project besides its breakpoints: the watches, and the kinds of
//! exception each adapter stops on. Kept in the data folder of Atelier, as the breakpoints are.

use super::model::Filter;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

/// The kinds of exception of an adapter, as it told them, and those the user chose.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exceptions {
    /// The filters the adapter offered the last time it was started.
    #[serde(default)]
    pub filters: Vec<Filter>,
    /// The filters that are on; none while the user did not choose (those of the adapter by
    /// default are on).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<Vec<String>>,
}

impl Exceptions {
    /// The filters that are on.
    pub fn on(&self) -> Vec<String> {
        match &self.chosen {
            Some(chosen) => chosen.clone(),
            None => (self.filters.iter())
                .filter(|f| f.default)
                .map(|f| f.id.clone())
                .collect(),
        }
    }

    /// Turns a filter on or off.
    pub fn set(&mut self, id: &str, on: bool) {
        let mut chosen = self.on();
        chosen.retain(|c| c != id);
        if on {
            chosen.push(id.to_string());
        }
        // In the order of the adapter.
        let order = |c: &String| self.filters.iter().position(|f| f.id == *c);
        chosen.sort_by_key(order);
        self.chosen = Some(chosen);
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    #[serde(default)]
    watches: Vec<String>,
    /// By the `adapterID` of the adapter: `codelldb`, `pwa-node`, `debugpy`, `java`.
    #[serde(default)]
    exceptions: HashMap<String, Exceptions>,
    /// Mute Breakpoints: none is given to the adapter, each keeps whether it is on.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    muted: bool,
}

#[derive(Default)]
pub struct Settings {
    saved: Saved,
    /// Where they are kept; nowhere without one.
    file: Option<PathBuf>,
}

impl Settings {
    /// The settings of the project `root`, as they were left; `base` is the data folder.
    pub fn load(base: &Path, root: &Path) -> Self {
        let file = super::breakpoints::file_of(base, "debugger", root);
        let saved = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            saved,
            file: Some(file),
        }
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.saved) {
            let _ = fs::write(file, text);
        }
    }

    /// The expressions watched, in order.
    pub fn watches(&self) -> &[String] {
        &self.saved.watches
    }

    /// Adds a watch at the end; an empty one or one already there is not.
    pub fn add_watch(&mut self, expression: &str) {
        let expression = expression.trim();
        if expression.is_empty() || self.saved.watches.iter().any(|w| w == expression) {
            return;
        }
        self.saved.watches.push(expression.to_string());
        self.save();
    }

    /// Changes a watch; emptied, it is removed.
    pub fn edit_watch(&mut self, index: usize, expression: &str) {
        let expression = expression.trim();
        if expression.is_empty() {
            return self.remove_watch(index);
        }
        if let Some(watch) = self.saved.watches.get_mut(index) {
            *watch = expression.to_string();
            self.save();
        }
    }

    pub fn remove_watch(&mut self, index: usize) {
        if index < self.saved.watches.len() {
            self.saved.watches.remove(index);
            self.save();
        }
    }

    /// The kinds of exception of every adapter that told them, by `adapterID`.
    pub fn exceptions(&self) -> &HashMap<String, Exceptions> {
        &self.saved.exceptions
    }

    /// The filters that are on, by `adapterID`, for the adapters the user chose for.
    pub fn chosen(&self) -> HashMap<String, Vec<String>> {
        (self.saved.exceptions.iter())
            .filter(|(_, e)| e.chosen.is_some())
            .map(|(adapter, e)| (adapter.clone(), e.on()))
            .collect()
    }

    /// An adapter told the kinds of exception it stops on.
    pub fn learn(&mut self, adapter: &str, filters: Vec<Filter>) {
        let known = self
            .saved
            .exceptions
            .entry(adapter.to_string())
            .or_default();
        if known.filters != filters {
            known.filters = filters;
            self.save();
        }
    }

    /// Whether the breakpoints are muted.
    pub fn muted(&self) -> bool {
        self.saved.muted
    }

    pub fn set_muted(&mut self, muted: bool) {
        if self.saved.muted != muted {
            self.saved.muted = muted;
            self.save();
        }
    }

    /// Turns a kind of exception of an adapter on or off.
    pub fn set_exception(&mut self, adapter: &str, filter: &str, on: bool) {
        if let Some(known) = self.saved.exceptions.get_mut(adapter) {
            known.set(filter, on);
            self.save();
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/debugging/settings_tests.rs"]
mod tests;
