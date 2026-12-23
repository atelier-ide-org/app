//! The environments of the HTTP Client: `http-client.env.json` and
//! `http-client.private.env.json` (secrets, kept out of Git), next to the `.http` file or in a
//! folder above it up to the project.
//!
//! ```json
//! { "dev": { "host": "localhost:8080" }, "prod": { "host": "example.com" } }
//! ```
//!
//! The values of `$shared` go to every environment; those of the private file win over the
//! others.

use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub const PUBLIC: &str = "http-client.env.json";
pub const PRIVATE: &str = "http-client.private.env.json";
const SHARED: &str = "$shared";

pub type Values = BTreeMap<String, String>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environments {
    /// Each environment by name, its values merged.
    pub all: BTreeMap<String, Values>,
    /// The files read, and their time of change, to read them again once changed.
    pub files: Vec<(PathBuf, Option<SystemTime>)>,
    /// What could not be read, for the window.
    pub errors: Vec<String>,
}

impl Environments {
    pub fn names(&self) -> Vec<String> {
        self.all.keys().cloned().collect()
    }

    /// The values of an environment; none without one.
    pub fn values(&self, name: Option<&str>) -> Values {
        name.and_then(|n| self.all.get(n))
            .cloned()
            .unwrap_or_default()
    }

    /// Whether a file read changed, or a file appeared.
    pub fn stale(&self, dir: &Path, root: &Path) -> bool {
        let found = find(dir, root);
        let paths: Vec<&PathBuf> = self.files.iter().map(|(p, _)| p).collect();
        let found: Vec<&PathBuf> = found.iter().flatten().collect();
        paths != found
            || self
                .files
                .iter()
                .any(|(path, time)| modified(path) != *time)
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The environment files for a `.http` file in `dir`: the nearest public one and the nearest
/// private one, from `dir` up to `root`.
pub fn find(dir: &Path, root: &Path) -> [Option<PathBuf>; 2] {
    let mut found = [None, None];
    for folder in dir.ancestors() {
        for (slot, name) in found.iter_mut().zip([PUBLIC, PRIVATE]) {
            let path = folder.join(name);
            if slot.is_none() && path.is_file() {
                *slot = Some(path);
            }
        }
        if folder == root || !folder.starts_with(root) {
            break;
        }
    }
    found
}

/// Reads the environments for a `.http` file in `dir`.
pub fn load(dir: &Path, root: &Path) -> Environments {
    let mut environments = Environments::default();
    for path in find(dir, root).into_iter().flatten() {
        let time = modified(&path);
        let read = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| parse(&text));
        match read {
            Ok(file) => merge(&mut environments.all, file),
            Err(error) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                environments.errors.push(format!("{name}: {error}"));
            }
        }
        environments.files.push((path, time));
    }
    share(&mut environments.all);
    environments
}

/// The environments of the text of an environment file, `$shared` among them.
pub fn parse(text: &str) -> Result<BTreeMap<String, Values>, String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let Value::Object(object) = value else {
        return Err(tr!("http.env_not_object").into());
    };
    let mut all: BTreeMap<String, Values> = BTreeMap::new();
    for (name, values) in &object {
        let Value::Object(values) = values else {
            return Err(trf!("http.env_values_not_object", name = name));
        };
        let values = values
            .iter()
            .map(|(key, value)| (key.clone(), text_of(value)))
            .collect();
        all.insert(name.clone(), values);
    }
    Ok(all)
}

/// Gives the values of `$shared` to every environment that has not its own, and takes it out.
pub fn share(all: &mut BTreeMap<String, Values>) {
    if let Some(shared) = all.remove(SHARED) {
        for values in all.values_mut() {
            for (key, value) in &shared {
                values.entry(key.clone()).or_insert_with(|| value.clone());
            }
        }
    }
}

/// The values of `file` over those of `into`, environment by environment.
pub fn merge(into: &mut BTreeMap<String, Values>, file: BTreeMap<String, Values>) {
    for (name, values) in file {
        into.entry(name).or_default().extend(values);
    }
}

/// A value of an environment as it goes in a request: a string without its quotes, anything
/// else as JSON.
fn text_of(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/http/env/tests.rs"]
mod tests;
