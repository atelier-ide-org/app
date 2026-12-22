//! What a suggestion is asked with: when to ask (the caret, the file) and the part of the text
//! sent around the caret.

use std::{ops::Range, path::Path};

/// Bytes of text sent before the caret at most, cut at the start of a line.
pub const PREFIX_MAX: usize = 6000;
/// Bytes of text sent after the caret at most, cut at the end of a line.
pub const SUFFIX_MAX: usize = 2000;

/// The text sent with a request: the part before the caret and the part after it, both cut on
/// line boundaries past [`PREFIX_MAX`] and [`SUFFIX_MAX`]. A single line longer than the limit
/// is cut inside, on a character boundary.
pub fn window(text: &str, cursor: usize) -> (Range<usize>, Range<usize>) {
    let cursor = text.floor_char_boundary(cursor.min(text.len()));
    let start = if cursor > PREFIX_MAX {
        let from = text.ceil_char_boundary(cursor - PREFIX_MAX);
        if text.as_bytes()[from - 1] == b'\n' {
            from
        } else {
            text[from..cursor].find('\n').map_or(from, |i| from + i + 1)
        }
    } else {
        0
    };
    let end = if text.len() - cursor > SUFFIX_MAX {
        let to = text.floor_char_boundary(cursor + SUFFIX_MAX);
        text[cursor..to].rfind('\n').map_or(to, |i| cursor + i)
    } else {
        text.len()
    };
    (start..cursor, cursor..end)
}

/// The caret is where a suggestion makes sense: at the end of its line, or before what is left
/// of it when that is only closing brackets, quotes, separators and blanks (`foo(|)`).
pub fn caret_fits(after: &str) -> bool {
    after
        .chars()
        .all(|c| c.is_whitespace() || ")]}>\"'`;,".contains(c))
}

/// Files whose content is never sent: environment files, keys and certificates, anything named
/// as a secret or a credential.
pub fn excluded(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name.starts_with(".env")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"]
            .iter()
            .any(|key| name.starts_with(key))
        || name.contains("secret")
        || name.contains("credential")
}

/// Where the editor is, for the decision to ask for a suggestion.
#[derive(Clone, Copy, Debug)]
pub struct Trigger<'a> {
    /// Inline completion is on (the status bar toggle).
    pub enabled: bool,
    pub focused: bool,
    pub read_only: bool,
    /// Some text is selected.
    pub selection: bool,
    /// The carets of the editor, the primary one included.
    pub carets: usize,
    /// The completion popup, or another list of the editor, is open.
    pub popup: bool,
    /// The rest of the caret's line after it.
    pub after: &'a str,
    /// The file, none for a document never saved.
    pub path: Option<&'a Path>,
}

/// Whether a suggestion may be asked for.
pub fn may_trigger(t: &Trigger) -> bool {
    t.enabled
        && t.focused
        && !t.read_only
        && !t.selection
        && t.carets == 1
        && !t.popup
        && caret_fits(t.after)
        && !t.path.is_some_and(excluded)
}

#[cfg(test)]
#[path = "../../../../test/features/ai/inline/context_tests.rs"]
mod tests;
