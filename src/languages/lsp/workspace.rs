//! The changes a language server asks the IDE to make to the files of the project
//! (`workspace/applyEdit`), and the ones its commands give back: a `WorkspaceEdit` read into
//! operations, the edits of each file turned into byte ranges of the text it has now.
//!
//! The functions here only compute; the window applies the operations, to the open documents (as
//! one change undone in one step) and to the files on disk.

use crate::languages::{
    TextEdit,
    lsp::{Client, from_position, normalize_uri, uri_to_path},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Weak,
};

/// A change of a `WorkspaceEdit`, in the order the server gave them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Operation {
    /// The edits of a file, as byte ranges of its text.
    Edit { path: PathBuf, edits: Vec<TextEdit> },
    Create {
        path: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Rename {
        from: PathBuf,
        to: PathBuf,
        overwrite: bool,
        ignore_if_exists: bool,
    },
    Delete {
        path: PathBuf,
        recursive: bool,
        ignore_if_not_exists: bool,
    },
}

/// The byte ranges of protocol edits (`{range, newText}`) in `text`. Annotated edits are plain
/// edits here; snippet edits keep their text as it is.
pub fn text_edits(edits: &Value, text: &str) -> Vec<TextEdit> {
    edits
        .as_array()
        .map(|list| {
            list.iter()
                .filter_map(|e| {
                    let range = &e["range"];
                    let start = from_position(
                        text,
                        range["start"]["line"].as_u64()? as usize,
                        range["start"]["character"].as_u64()? as usize,
                    );
                    let end = from_position(
                        text,
                        range["end"]["line"].as_u64()? as usize,
                        range["end"]["character"].as_u64()? as usize,
                    );
                    let new_text = e["newText"]
                        .as_str()
                        .or_else(|| e["snippet"]["value"].as_str())?;
                    Some(TextEdit {
                        range: start..end.max(start),
                        new_text: new_text.to_string(),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

type Read<'a> = dyn FnMut(&Path) -> Option<String> + 'a;

/// The files created, renamed or edited by a `WorkspaceEdit` so far, by address, with the text
/// they have then.
type Made = Vec<(String, String)>;

fn path_of(uri: &str) -> Result<PathBuf, String> {
    uri_to_path(uri).ok_or_else(|| trf!("lsp.not_a_file", uri = uri))
}

/// The text of a file as the edit has it so far.
fn text_of(uri: &str, made: &Made, read: &mut Read) -> Result<(PathBuf, String), String> {
    let path = path_of(uri)?;
    let key = normalize_uri(uri);
    if let Some((_, text)) = made.iter().rev().find(|(k, _)| *k == key) {
        return Ok((path, text.clone()));
    }
    let text = read(&path).ok_or_else(|| trf!("lsp.cannot_read", path = path.display()))?;
    Ok((path, text))
}

fn push_edit(
    uri: &str,
    edits: &Value,
    made: &mut Made,
    read: &mut Read,
    out: &mut Vec<Operation>,
) -> Result<(), String> {
    let (path, text) = text_of(uri, made, read)?;
    let edits = text_edits(edits, &text);
    if edits.is_empty() {
        return Ok(());
    }
    // A file edited twice is edited from what the first edit made of it.
    let new = apply_text_edits(&text, &edits)?;
    made.push((normalize_uri(uri), new));
    out.push(Operation::Edit { path, edits });
    Ok(())
}

/// The operations of a `WorkspaceEdit`. `read` gives the text a file has now (the one of its open
/// document, else the one on disk), None when it cannot be read; a file the edit creates is empty.
pub fn plan(edit: &Value, read: &mut Read) -> Result<Vec<Operation>, String> {
    let mut out = Vec::new();
    let mut made: Made = Vec::new();
    if let Some(changes) = edit["documentChanges"].as_array() {
        for change in changes {
            let flag = |name: &str| change["options"][name].as_bool().unwrap_or(false);
            match change["kind"].as_str() {
                Some("create") => {
                    let uri = change["uri"].as_str().unwrap_or("");
                    let path = path_of(uri)?;
                    made.push((normalize_uri(uri), String::new()));
                    out.push(Operation::Create {
                        path,
                        overwrite: flag("overwrite"),
                        ignore_if_exists: flag("ignoreIfExists"),
                    });
                }
                Some("rename") => {
                    let old = change["oldUri"].as_str().unwrap_or("");
                    let new = change["newUri"].as_str().unwrap_or("");
                    let (from, to) = (path_of(old)?, path_of(new)?);
                    // The text moves with the file.
                    if let Ok((_, text)) = text_of(old, &made, read) {
                        made.push((normalize_uri(new), text));
                    }
                    out.push(Operation::Rename {
                        from,
                        to,
                        overwrite: flag("overwrite"),
                        ignore_if_exists: flag("ignoreIfExists"),
                    });
                }
                Some("delete") => {
                    let path = path_of(change["uri"].as_str().unwrap_or(""))?;
                    out.push(Operation::Delete {
                        path,
                        recursive: flag("recursive"),
                        ignore_if_not_exists: flag("ignoreIfNotExists"),
                    });
                }
                _ => {
                    let Some(uri) = change["textDocument"]["uri"].as_str() else {
                        continue;
                    };
                    push_edit(uri, &change["edits"], &mut made, read, &mut out)?;
                }
            }
        }
    } else if let Some(changes) = edit["changes"].as_object() {
        for (uri, edits) in changes {
            push_edit(uri, edits, &mut made, read, &mut out)?;
        }
    }
    Ok(out)
}

/// The text with the edits made, all of them ranges of the text as it is. Refused when two edits
/// overlap or one falls outside the text: the server read another version of the file.
pub fn apply_text_edits(text: &str, edits: &[TextEdit]) -> Result<String, String> {
    let mut sorted: Vec<(usize, &TextEdit)> = edits.iter().enumerate().collect();
    // Edits at the same place keep the order of the server.
    sorted.sort_by_key(|(i, e)| (e.range.start, e.range.end, *i));
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for (_, edit) in sorted {
        let range = &edit.range;
        if range.start < at
            || range.end > text.len()
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            return Err(tr!("lsp.edits_overlap").into());
        }
        out.push_str(&text[at..range.start]);
        out.push_str(&edit.new_text);
        at = range.end;
    }
    out.push_str(&text[at..]);
    Ok(out)
}

/// A `WorkspaceEdit` for the window to apply: asked by the server (`workspace/applyEdit`), which
/// waits for the answer, or given back by one of its commands.
pub struct ServerEdit {
    pub label: Option<String>,
    pub edit: Value,
    /// The server that asked, and the id of its request.
    reply: Option<(Weak<Client>, Value)>,
}

impl ServerEdit {
    pub(crate) fn new(
        label: Option<String>,
        edit: Value,
        reply: Option<(Weak<Client>, Value)>,
    ) -> Self {
        Self { label, edit, reply }
    }

    /// Tells the server whether the edit was made, and why not.
    pub fn answer(self, result: &Result<(), String>) {
        let Some((client, id)) = self.reply else {
            return;
        };
        let Some(client) = client.upgrade() else {
            return;
        };
        let body = match result {
            Ok(()) => json!({"applied": true}),
            Err(reason) => json!({"applied": false, "failureReason": reason}),
        };
        client.respond(id, body);
    }
}

#[cfg(test)]
#[path = "../../../test/languages/lsp/workspace/tests.rs"]
mod tests;
