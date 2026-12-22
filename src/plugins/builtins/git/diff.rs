//! Line diffs for the diff viewer and the editor gutter.

use crate::plugins::builtin::{LineMark, MarkKind, Revert};
use similar::{DiffOp, TextDiff};
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
    sync::{Arc, Mutex},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowKind {
    Equal,
    Deleted,
    Inserted,
    /// Old and new line replaced each other (side by side only).
    Changed,
    /// Unchanged lines hidden; the text is empty.
    Fold,
}

/// A line of the diff viewer. Line numbers are 1-based.
#[derive(Clone, Debug)]
pub struct Row {
    pub kind: RowKind,
    pub old: Option<(usize, String)>,
    pub new: Option<(usize, String)>,
    /// Hidden lines of a fold.
    pub hidden: usize,
}

fn normalize(text: &str) -> String {
    text.replace("\r\n", "\n")
}

fn ops(
    old: &str,
    new: &str,
    context: Option<usize>,
) -> (Vec<Vec<DiffOp>>, Vec<String>, Vec<String>) {
    let diff = TextDiff::from_lines(old, new);
    let groups = match context {
        Some(n) => diff.grouped_ops(n),
        None => vec![diff.ops().to_vec()],
    };
    let lines = |t: &str| t.lines().map(str::to_string).collect::<Vec<_>>();
    (groups, lines(old), lines(new))
}

fn fold(hidden: usize) -> Row {
    Row {
        kind: RowKind::Fold,
        old: None,
        new: None,
        hidden,
    }
}

/// Side-by-side rows. With `context`, unchanged lines further than `context` lines from a change
/// are folded.
pub fn side_by_side(old: &str, new: &str, context: Option<usize>) -> Vec<Row> {
    let (old, new) = (normalize(old), normalize(new));
    let (groups, a, b) = ops(&old, &new, context);
    let line =
        |lines: &[String], i: usize| Some((i + 1, lines.get(i).cloned().unwrap_or_default()));
    let mut rows = Vec::new();
    let mut shown_old = 0;
    for group in groups {
        let Some(first) = group.first() else { continue };
        let start = first.old_range().start;
        if context.is_some() && start > shown_old {
            rows.push(fold(start - shown_old));
        }
        for op in &group {
            match *op {
                DiffOp::Equal {
                    old_index,
                    new_index,
                    len,
                } => {
                    rows.extend((0..len).map(|i| Row {
                        kind: RowKind::Equal,
                        old: line(&a, old_index + i),
                        new: line(&b, new_index + i),
                        hidden: 0,
                    }));
                }
                DiffOp::Delete {
                    old_index, old_len, ..
                } => {
                    rows.extend((0..old_len).map(|i| Row {
                        kind: RowKind::Deleted,
                        old: line(&a, old_index + i),
                        new: None,
                        hidden: 0,
                    }));
                }
                DiffOp::Insert {
                    new_index, new_len, ..
                } => {
                    rows.extend((0..new_len).map(|i| Row {
                        kind: RowKind::Inserted,
                        old: None,
                        new: line(&b, new_index + i),
                        hidden: 0,
                    }));
                }
                DiffOp::Replace {
                    old_index,
                    old_len,
                    new_index,
                    new_len,
                } => {
                    rows.extend((0..old_len.max(new_len)).map(|i| Row {
                        kind: RowKind::Changed,
                        old: (i < old_len).then(|| line(&a, old_index + i)).flatten(),
                        new: (i < new_len).then(|| line(&b, new_index + i)).flatten(),
                        hidden: 0,
                    }));
                }
            }
        }
        shown_old = group.last().map_or(shown_old, |op| op.old_range().end);
    }
    if context.is_some() && shown_old < a.len() && !rows.is_empty() {
        rows.push(fold(a.len() - shown_old));
    }
    rows
}

/// Unified rows: deleted lines then inserted lines; `Changed` is never used.
pub fn unified(old: &str, new: &str, context: Option<usize>) -> Vec<Row> {
    let mut rows = Vec::new();
    let mut inserted = Vec::new();
    for row in side_by_side(old, new, context) {
        if row.kind == RowKind::Changed {
            if let Some(old) = row.old {
                rows.push(Row {
                    kind: RowKind::Deleted,
                    old: Some(old),
                    new: None,
                    hidden: 0,
                });
            }
            if let Some(new) = row.new {
                inserted.push(Row {
                    kind: RowKind::Inserted,
                    old: None,
                    new: Some(new),
                    hidden: 0,
                });
            }
        } else {
            rows.append(&mut inserted);
            rows.push(row);
        }
    }
    rows.append(&mut inserted);
    rows
}

/// Index of the first row of each change block.
pub fn change_starts(rows: &[Row]) -> Vec<usize> {
    let changed = |r: &Row| !matches!(r.kind, RowKind::Equal | RowKind::Fold);
    (0..rows.len())
        .filter(|&i| changed(&rows[i]) && (i == 0 || !changed(&rows[i - 1])))
        .collect()
}

/// Gutter markers of `new` compared with `old`, each with what puts its block back.
pub fn line_marks(old: &str, new: &str) -> Vec<LineMark> {
    let (old, new) = (normalize(old), normalize(new));
    let diff = TextDiff::from_lines(&old, &new);
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    // The old lines of a block, whole.
    let whole = |start: usize, len: usize| -> String {
        let end = (start + len).min(old_lines.len());
        old_lines[start.min(end)..end].concat()
    };
    // The same, without the end of the last line: what the tooltip shows.
    let shown = |text: &str| -> Arc<str> { text.strip_suffix('\n').unwrap_or(text).into() };
    let mut marks = Vec::new();
    for op in diff.ops() {
        let (old_range, new_range) = (op.old_range(), op.new_range());
        let text = whole(old_range.start, old_range.len());
        let revert = Some(Arc::new(Revert {
            lines: new_range.clone(),
            text: text.clone(),
        }));
        let (kind, was) = match op {
            DiffOp::Equal { .. } => continue,
            DiffOp::Delete { new_index, .. } => {
                marks.push(LineMark {
                    line: *new_index,
                    kind: MarkKind::Deleted,
                    before: Some(shown(&text)),
                    revert,
                });
                continue;
            }
            DiffOp::Insert { .. } => (MarkKind::Added, None),
            DiffOp::Replace { .. } => (MarkKind::Modified, Some(shown(&text))),
        };
        marks.extend(new_range.map(|line| LineMark {
            line,
            kind,
            before: was.clone(),
            revert: revert.clone(),
        }));
    }
    marks
}

/// A change of a file: lines `old` of the old text that became lines `new` of the new one
/// (0-based, the end excluded; an empty range where one text has none).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Hunk {
    pub old: Range<usize>,
    pub new: Range<usize>,
    /// The old and new lines, their ends included.
    pub before: String,
    pub after: String,
}

impl Hunk {
    /// What the hunk is known by from one diff to the next: its place in the old text, which
    /// does not move while the new one is edited elsewhere, and its new lines.
    pub fn key(&self) -> String {
        format!("{}:{}:{}", self.old.start, self.old.end, self.after)
    }
}

/// The changes of `new` compared with `old`, line ends ignored.
pub fn hunks(old: &str, new: &str) -> Vec<Hunk> {
    let (old, new) = (normalize(old), normalize(new));
    let diff = TextDiff::from_lines(&old, &new);
    let old_lines: Vec<&str> = old.split_inclusive('\n').collect();
    let new_lines: Vec<&str> = new.split_inclusive('\n').collect();
    let mut hunks: Vec<Hunk> = Vec::new();
    for op in diff.ops() {
        if matches!(op, DiffOp::Equal { .. }) {
            continue;
        }
        let (o, n) = (op.old_range(), op.new_range());
        // A deletion right before an insertion is one change.
        if let Some(last) = hunks.last_mut()
            && last.old.end == o.start
            && last.new.end == n.start
        {
            last.old.end = o.end;
            last.new.end = n.end;
            last.before.push_str(&old_lines[o].concat());
            last.after.push_str(&new_lines[n].concat());
            continue;
        }
        hunks.push(Hunk {
            before: old_lines[o.clone()].concat(),
            after: new_lines[n.clone()].concat(),
            old: o,
            new: n,
        });
    }
    hunks
}

/// The old text with the changes of the new one that `keep` takes, the others left out: what
/// a commit of some of the changes of a file records. The line ends are the ones of the old
/// text (of the new one for a file that had none).
pub fn apply(old: &str, new: &str, keep: impl Fn(&Hunk) -> bool) -> String {
    let crlf = if old.is_empty() {
        new.contains("\r\n")
    } else {
        old.contains("\r\n")
    };
    let normalized = normalize(old);
    let old_lines: Vec<&str> = normalized.split_inclusive('\n').collect();
    let mut out = String::with_capacity(old.len().max(new.len()));
    let mut at = 0;
    for hunk in hunks(old, new) {
        out.push_str(&old_lines[at..hunk.old.start].concat());
        out.push_str(if keep(&hunk) {
            &hunk.after
        } else {
            &hunk.before
        });
        at = hunk.old.end;
    }
    out.push_str(&old_lines[at.min(old_lines.len())..].concat());
    if crlf { out.replace('\n', "\r\n") } else { out }
}

/// The hunks checked for the commit, shared by the Commit tool window and the diff tabs of the
/// working copy: the Git plugin says what is checked, a tab says which hunk was clicked.
#[derive(Clone, Default)]
pub struct HunkChecks(Arc<Mutex<Checks>>);

#[derive(Default)]
struct Checks {
    /// By file: whether it goes into the commit, and the keys of its hunks left out.
    files: HashMap<String, (bool, BTreeSet<String>)>,
    /// The hunks clicked in a diff tab since the plugin last took them.
    toggled: Vec<Toggle>,
}

/// A hunk checked or unchecked in a diff tab, with the keys of all the hunks of its file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toggle {
    pub path: String,
    pub key: String,
    pub on: bool,
    pub keys: Vec<String>,
}

impl HunkChecks {
    fn lock(&self) -> std::sync::MutexGuard<'_, Checks> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Whether the hunk `key` of `path` goes into the commit; None for a file the Commit tool
    /// window does not list.
    pub fn checked(&self, path: &str, key: &str) -> Option<bool> {
        let checks = self.lock();
        let (on, excluded) = checks.files.get(path)?;
        Some(*on && !excluded.contains(key))
    }

    /// Says that a hunk was clicked in a diff tab.
    pub fn toggle(&self, toggle: Toggle) {
        self.lock().toggled.push(toggle);
    }

    /// The hunks clicked since the last call.
    pub fn take_toggled(&self) -> Vec<Toggle> {
        std::mem::take(&mut self.lock().toggled)
    }

    /// What is checked now, by file: whether it goes into the commit, and its hunks left out.
    pub fn publish(&self, files: HashMap<String, (bool, BTreeSet<String>)>) {
        let mut checks = self.lock();
        if checks.files != files {
            checks.files = files;
        }
    }

    /// True while a diff tab holds them too.
    pub fn shared(&self) -> bool {
        Arc::strong_count(&self.0) > 1
    }
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/git/diff/tests.rs"]
mod tests;
