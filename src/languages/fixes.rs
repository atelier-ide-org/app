//! The fixes a language server marks as safe to apply without asking, for the Cleanup of the
//! commit and the Fix buttons of the analysis before a commit: the fix of all the problems of a
//! file (`source.fixAll`), and the preferred quick fix of a problem (`isPreferred`).

use super::{TextEdit, lsp};
use serde_json::Value;
use std::ops::Range;

/// A fix safe to apply without asking.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SafeFix {
    pub title: String,
    pub edits: Vec<TextEdit>,
    /// The byte offset of the problem it fixes; None for a fix of the whole file.
    pub at: Option<usize>,
}

/// Whether an action of `textDocument/codeAction` may be applied without asking: a fix of all
/// the problems of a file, or the quick fix the server prefers for a problem.
pub fn is_safe(action: &Value) -> bool {
    let kind = action["kind"].as_str().unwrap_or("");
    if kind == "source.fixAll" || kind.starts_with("source.fixAll.") {
        return true;
    }
    action["isPreferred"].as_bool() == Some(true)
        && (kind == "quickfix" || kind.starts_with("quickfix."))
}

/// The safe fixes of an answer of `textDocument/codeAction` for the document `uri` whose text is
/// `snapshot`; `at` is the place of the problem the request was made for.
pub fn from_server(result: &Value, uri: &str, snapshot: &str, at: Option<usize>) -> Vec<SafeFix> {
    let Some(actions) = result.as_array() else {
        return Vec::new();
    };
    actions
        .iter()
        .filter(|action| is_safe(action))
        .filter_map(|action| {
            let fix =
                lsp::convert::fixes_from_server(&Value::Array(vec![action.clone()]), uri, snapshot)
                    .pop()?;
            let whole = action["kind"]
                .as_str()
                .is_some_and(|k| k.starts_with("source.fixAll"));
            let place = action["diagnostics"][0]["range"]["start"]
                .as_object()
                .and_then(|start| {
                    Some(lsp::from_position(
                        snapshot,
                        start.get("line")?.as_u64()? as usize,
                        start.get("character")?.as_u64()? as usize,
                    ))
                });
            Some(SafeFix {
                title: fix.title,
                edits: fix.edits,
                at: if whole { None } else { place.or(at) },
            })
        })
        .collect()
}

/// Whether two changes touch: they overlap, or insert at the same place.
fn touch(a: &Range<usize>, b: &Range<usize>) -> bool {
    (a.start < b.end && b.start < a.end) || a.start == b.start
}

/// The edits of the fixes to apply together: the fixes of the whole file first, then the
/// others in their order, each left out when it touches what a fix taken before changes (or
/// when its own edits touch each other).
pub fn select(fixes: &[SafeFix]) -> Vec<TextEdit> {
    let mut order: Vec<&SafeFix> = fixes.iter().filter(|f| f.at.is_none()).collect();
    order.extend(fixes.iter().filter(|f| f.at.is_some()));
    let mut taken: Vec<TextEdit> = Vec::new();
    for fix in order {
        let crossed = fix
            .edits
            .iter()
            .enumerate()
            .any(|(i, a)| fix.edits[i + 1..].iter().any(|b| touch(&a.range, &b.range)));
        let clashes = fix
            .edits
            .iter()
            .any(|e| taken.iter().any(|t| touch(&e.range, &t.range)));
        if fix.edits.is_empty() || crossed || clashes {
            continue;
        }
        taken.extend(fix.edits.iter().cloned());
    }
    taken
}

#[cfg(test)]
#[path = "../../test/languages/fixes/tests.rs"]
mod tests;
