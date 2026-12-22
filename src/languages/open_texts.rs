//! The text of the files open in the IDE, changes not saved yet included. The refactorings that
//! read other files (the calls a change of signature edits, the files a rename changes, the
//! places a language server gives in them) read an open file here, so that their edits land
//! where its document has its text; a file that is not open is read from disk.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex},
};

struct Entry {
    text: Arc<String>,
    /// Who gave it by [`publish`], and the revision and the length of the document it was taken
    /// at; None when it was given by [`set`].
    taken: Option<(usize, u64, usize)>,
}

static OPEN: LazyLock<Mutex<HashMap<String, Entry>>> = LazyLock::new(Mutex::default);

/// A path in one form, whatever its prefix (`\\?\`) and, on Windows, its case.
fn key(path: &Path) -> String {
    let text = crate::project::simplify(path)
        .components()
        .collect::<PathBuf>()
        .to_string_lossy()
        .replace('\\', "/");
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

/// The open documents of the IDE (`owner`: 0), with their revision: the text of the ones that
/// changed since the last call is taken, the ones `owner` no longer gives are forgotten. The
/// indexes of the ones that changed (or are new).
pub fn publish<'a>(
    owner: usize,
    docs: impl IntoIterator<Item = (&'a Path, u64, &'a str)>,
) -> Vec<usize> {
    let Ok(mut open) = OPEN.lock() else {
        return Vec::new();
    };
    let mut changed = Vec::new();
    let mut given: HashSet<String> = HashSet::new();
    for (index, (path, revision, text)) in docs.into_iter().enumerate() {
        let key = key(path);
        let taken = Some((owner, revision, text.len()));
        if open.get(&key).is_none_or(|e| e.taken != taken) {
            open.insert(
                key.clone(),
                Entry {
                    text: Arc::new(text.to_string()),
                    taken,
                },
            );
            changed.push(index);
        }
        given.insert(key);
    }
    open.retain(|k, e| e.taken.is_none_or(|t| t.0 != owner) || given.contains(k.as_str()));
    changed
}

/// Gives the text of an open file, for the tests ([`publish`] gives the IDE's).
#[cfg(test)]
pub fn set(path: &Path, text: &str) {
    if let Ok(mut open) = OPEN.lock() {
        open.insert(
            key(path),
            Entry {
                text: Arc::new(text.to_string()),
                taken: None,
            },
        );
    }
}

/// Forgets a file given by [`set`].
#[cfg(test)]
pub fn remove(path: &Path) {
    if let Ok(mut open) = OPEN.lock() {
        open.remove(&key(path));
    }
}

/// The text of the file when it is open.
pub fn get(path: &Path) -> Option<Arc<String>> {
    OPEN.lock().ok()?.get(&key(path)).map(|e| e.text.clone())
}

/// The text of the file: its document's when it is open, else the one on disk.
pub fn read(path: &Path) -> Option<String> {
    match get(path) {
        Some(text) => Some(text.as_ref().clone()),
        None => std::fs::read_to_string(path).ok(),
    }
}

#[cfg(test)]
#[path = "../../test/languages/open_texts/tests.rs"]
mod tests;
