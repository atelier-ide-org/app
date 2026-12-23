//! The changes a language server asks the IDE to make (`workspace/applyEdit`), after a refactoring
//! that runs one of its commands: an open document changes at the places of the edits, as one
//! step of its undo history, and stays to be saved (its file is not written, even when it has
//! changes not saved yet); a file that is not open is written. Files are created, renamed and
//! deleted as the edit says: an open file renamed moves as it is on disk, its document following
//! it. Nothing is changed when a part of the edit cannot be made; the server is told.

use super::Ide;
use crate::languages::lsp::workspace::{Operation, apply_text_edits, plan};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn canonical(path: &Path) -> PathBuf {
    path.canonicalize().unwrap_or_else(|_| path.to_path_buf())
}

impl Ide {
    /// Makes the changes the language servers asked for since the last frame, and answers them.
    pub(super) fn apply_server_edits(&mut self) {
        for request in self.languages.server_edits() {
            let result = self.apply_workspace_edit(&request.edit, request.label.as_deref());
            match &result {
                Ok(0) => {}
                Ok(changed) => {
                    self.status = match &request.label {
                        Some(label) => trf!(
                            "server_edit_applied_label",
                            label = label,
                            changed = changed
                        ),
                        None => trf!("server_edit_applied", changed = changed),
                    }
                }
                Err(reason) => self.status = format!("{}{reason}", tr!("error_prefix")),
            }
            request.answer(&result.map(|_| ()));
        }
    }

    /// The index of the open document of a file, the one its changes are made in. Not one still
    /// being read (its text is not there yet) nor one shown as an image: its file changes.
    pub(super) fn document_of(&self, path: &Path) -> Option<usize> {
        let wanted = canonical(path);
        self.documents.iter().position(|d| {
            d.loading.is_none()
                && !d.binary
                && d.diff.is_none()
                && d.path
                    .as_ref()
                    .is_some_and(|p| *p == wanted || canonical(p) == wanted)
        })
    }

    /// Makes the changes of a `WorkspaceEdit`, after a label in the Local History when they
    /// touch several files. How many files changed.
    fn apply_workspace_edit(
        &mut self,
        edit: &serde_json::Value,
        label: Option<&str>,
    ) -> Result<usize, String> {
        let operations = {
            let mut read = |path: &Path| match self.document_of(path) {
                Some(index) => Some(self.documents[index].text.clone()),
                None => fs::read_to_string(path).ok(),
            };
            plan(edit, &mut read)?
        };
        // Every text first: a part that cannot be made leaves everything as it was.
        let mut texts: Vec<Option<String>> = Vec::with_capacity(operations.len());
        let mut current: Vec<(PathBuf, String)> = Vec::new();
        for operation in &operations {
            texts.push(match operation {
                Operation::Edit { path, edits } => {
                    let key = canonical(path);
                    let before = match current.iter().rev().find(|(p, _)| *p == key) {
                        Some((_, text)) => text.clone(),
                        None => match self.document_of(path) {
                            Some(index) => self.documents[index].text.clone(),
                            None => fs::read_to_string(path).unwrap_or_default(),
                        },
                    };
                    let after = apply_text_edits(&before, edits)?;
                    current.push((key, after.clone()));
                    Some(after)
                }
                Operation::Create { path, .. } => {
                    current.push((canonical(path), String::new()));
                    None
                }
                // The text moves with the file: edits after the rename are made on it.
                Operation::Rename { from, to, .. } => {
                    let key = canonical(from);
                    let text = match current.iter().rev().find(|(p, _)| *p == key) {
                        Some((_, text)) => Some(text.clone()),
                        None => match self.document_of(from) {
                            Some(index) => Some(self.documents[index].text.clone()),
                            None => fs::read_to_string(from).ok(),
                        },
                    };
                    if let Some(text) = text {
                        current.push((canonical(to), text));
                    }
                    None
                }
                Operation::Delete { .. } => None,
            });
        }
        let files: std::collections::HashSet<PathBuf> = (operations.iter())
            .map(|operation| match operation {
                Operation::Edit { path, .. }
                | Operation::Create { path, .. }
                | Operation::Delete { path, .. } => canonical(path),
                Operation::Rename { from, .. } => canonical(from),
            })
            .collect();
        crate::features::local_history::label_before_server_edit(&self.root, files.len(), label);
        let mut changed = 0;
        for (operation, text) in operations.into_iter().zip(texts) {
            match operation {
                Operation::Edit { path, edits } => {
                    match self.document_of(&path) {
                        // An open document changes at the places of the edits, as one step of
                        // its undo history, and stays to be saved: its file is not written.
                        Some(index) => {
                            let doc = &mut self.documents[index];
                            doc.view.apply_ranges(&mut doc.text, &edits);
                        }
                        None => {
                            fs::write(&path, text.unwrap_or_default()).map_err(|e| e.to_string())?
                        }
                    }
                    changed += 1;
                }
                Operation::Create {
                    path,
                    overwrite,
                    ignore_if_exists,
                } => {
                    if path.exists() && !overwrite {
                        if ignore_if_exists {
                            continue;
                        }
                        return Err(trf!("server_edit_file_exists", path = path.display()));
                    }
                    if let Some(dir) = path.parent() {
                        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                    }
                    fs::write(&path, "").map_err(|e| e.to_string())?;
                    changed += 1;
                }
                Operation::Rename {
                    from,
                    to,
                    overwrite,
                    ignore_if_exists,
                } => {
                    if to.exists() && !overwrite {
                        if ignore_if_exists {
                            continue;
                        }
                        return Err(trf!("server_edit_file_exists", path = to.display()));
                    }
                    if let Some(dir) = to.parent() {
                        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                    }
                    // The file moves as it is on disk; its open document follows it, with the
                    // changes it has not saved yet.
                    let open = self.document_of(&from);
                    fs::rename(&from, &to).map_err(|e| e.to_string())?;
                    if let Some(index) = open {
                        self.documents[index].path = Some(canonical(&to));
                    }
                    changed += 1;
                }
                Operation::Delete {
                    path,
                    recursive,
                    ignore_if_not_exists,
                } => {
                    if !path.exists() {
                        if ignore_if_not_exists {
                            continue;
                        }
                        return Err(trf!("server_edit_file_missing", path = path.display()));
                    }
                    let removed = if path.is_dir() {
                        if recursive {
                            fs::remove_dir_all(&path)
                        } else {
                            fs::remove_dir(&path)
                        }
                    } else {
                        fs::remove_file(&path)
                    };
                    removed.map_err(|e| e.to_string())?;
                    changed += 1;
                }
            }
        }
        Ok(changed)
    }
}
