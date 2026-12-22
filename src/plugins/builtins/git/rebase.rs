//! Interactive rebase without an editor, as IntelliJ's: the commits from one of them to HEAD,
//! each picked, reworded, squashed, fixed up or dropped, in the order chosen. The list of
//! commands git reads (the todo) is written by the IDE and handed to git by
//! `GIT_SEQUENCE_EDITOR`; a new message is written to a file of the repository and set by an
//! `exec git commit --amend` after its commit, so the rebase never waits for an editor, even
//! when it stops on a conflict and is continued later.
//!
//! It also builds the patch of some of the changes of a commit, for "Cherry-Pick Selected
//! Changes".

use super::{diff::Hunk, repo::Repo};
use anyhow::{Result, bail};
use std::path::Path;

/// The folder of the repository (`.git`) the todo and the messages are written to.
pub const DIR: &str = "atelier-rebase";

/// What becomes of a commit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Pick,
    Reword,
    Squash,
    Fixup,
    Drop,
}

impl Action {
    pub const ALL: [Action; 5] = [
        Action::Pick,
        Action::Reword,
        Action::Squash,
        Action::Fixup,
        Action::Drop,
    ];

    /// The word of the todo; a reword is a pick followed by an amend of its message.
    pub fn word(self) -> &'static str {
        match self {
            Action::Pick | Action::Reword => "pick",
            Action::Squash => "squash",
            Action::Fixup => "fixup",
            Action::Drop => "drop",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::Pick => tr!("git.rebase_pick"),
            Action::Reword => tr!("git.rebase_reword"),
            Action::Squash => tr!("git.rebase_squash"),
            Action::Fixup => tr!("git.rebase_fixup"),
            Action::Drop => tr!("git.rebase_drop"),
        }
    }

    /// Melds into the commit before it.
    fn melds(self) -> bool {
        matches!(self, Action::Squash | Action::Fixup)
    }
}

/// A commit of the rebase.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub hash: String,
    pub subject: String,
    /// Its whole message.
    pub message: String,
    pub action: Action,
    /// The new message: of a reworded commit, or of the commit a squash ends (empty: the
    /// messages of the commits squashed, one after the other, as git writes them).
    pub edited: String,
}

impl Entry {
    pub fn new(hash: &str, subject: &str, message: &str) -> Self {
        Self {
            hash: hash.into(),
            subject: subject.into(),
            message: message.trim_end().into(),
            action: Action::Pick,
            edited: String::new(),
        }
    }
}

/// The commits to rebase from `log --format=%H%x1f%P%x1f%s%x1f%B%x1e`: the ones that are not
/// merges, and whether there were merges (a rebase makes their history straight).
pub fn parse_commits(out: &str) -> (Vec<Entry>, bool) {
    let mut entries = Vec::new();
    let mut merges = false;
    for record in out.split('\x1e') {
        let record = record.trim_start_matches(['\n', '\r']);
        let fields: Vec<&str> = record.splitn(4, '\x1f').collect();
        let [hash, parents, subject, message] = fields.as_slice() else {
            continue;
        };
        if parents.split_whitespace().count() > 1 {
            merges = true;
            continue;
        }
        entries.push(Entry::new(hash, subject, message));
    }
    (entries, merges)
}

/// Why the list cannot be run, as a key of the translations; None when it can.
pub fn check(entries: &[Entry]) -> Option<&'static str> {
    let first = entries.iter().find(|e| e.action != Action::Drop);
    if first.is_some_and(|e| e.action.melds()) {
        return Some("git.rebase_squash_first");
    }
    if entries
        .iter()
        .any(|e| e.action == Action::Reword && e.edited.trim().is_empty())
    {
        return Some("git.rebase_empty_message");
    }
    None
}

/// The file of a new message, in [`DIR`].
fn message_file(index: usize) -> String {
    format!("msg-{index}")
}

/// The command that sets the message of HEAD to the one of a file of [`DIR`].
fn amend(file: &str) -> String {
    format!(
        "exec git commit --amend --allow-empty --no-verify --cleanup=whitespace -F \
         \"$(git rev-parse --git-path {DIR}/{file})\""
    )
}

/// The todo of the rebase and the messages it reads: (file name in [`DIR`], text).
pub fn plan(entries: &[Entry]) -> (String, Vec<(String, String)>) {
    fn write(messages: &mut Vec<(String, String)>, lines: &mut Vec<String>, text: &str) {
        let file = message_file(messages.len());
        lines.push(amend(&file));
        messages.push((file, format!("{}\n", text.trim())));
    }
    let mut lines = Vec::new();
    let mut messages = Vec::new();
    // The message of the commit the squashes being read end in.
    let mut squashed: Option<String> = None;
    let kept: Vec<&Entry> = entries
        .iter()
        .filter(|e| e.action != Action::Drop)
        .collect();
    for entry in entries {
        lines.push(format!(
            "{} {} {}",
            entry.action.word(),
            entry.hash,
            entry.subject
        ));
        if entry.action == Action::Drop {
            continue;
        }
        if entry.action == Action::Reword && entry.edited.trim() != entry.message.trim() {
            write(&mut messages, &mut lines, &entry.edited);
        }
        if entry.action == Action::Squash && !entry.edited.trim().is_empty() {
            squashed = Some(entry.edited.clone());
        }
        // The last commit of a group: the next one kept does not meld into it.
        let at = kept.iter().position(|e| std::ptr::eq(*e, entry));
        let next = at.and_then(|i| kept.get(i + 1));
        if !next.is_some_and(|e| e.action.melds())
            && let Some(text) = squashed.take()
        {
            write(&mut messages, &mut lines, &text);
        }
    }
    (lines.join("\n") + "\n", messages)
}

/// The editor git runs on its todo: it writes the one of the IDE in its place.
pub fn sequence_editor() -> String {
    format!("cat \"$(git rev-parse --git-path {DIR}/todo)\" >")
}

/// The progress of the rebase stopped in `git_dir`: the commit it is at and how many it has
/// (the `exec` of a new message is not a commit).
pub fn progress(git_dir: &Path) -> Option<(usize, usize)> {
    let dir = git_dir.join("rebase-merge");
    let commits = |name: &str| -> Option<usize> {
        let text = std::fs::read_to_string(dir.join(name)).ok()?;
        Some(
            text.lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with('#'))
                .filter(|l| !matches!(l.split_whitespace().next(), Some("exec" | "x")))
                .count(),
        )
    };
    let done = commits("done")?;
    let left = commits("git-rebase-todo").unwrap_or(0);
    Some((done, done + left))
}

/// Rebases the commits of `entries` (oldest first) onto `base`, or from the root of the
/// history. Stops on a conflict with an error, the rebase in progress.
pub fn run(repo: &Repo, base: Option<&str>, entries: &[Entry]) -> Result<String> {
    if let Some(key) = check(entries) {
        bail!(crate::i18n::t(key));
    }
    let dir = repo.git_dir().join(DIR);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let (todo, messages) = plan(entries);
    std::fs::write(dir.join("todo"), todo)?;
    for (file, text) in messages {
        std::fs::write(dir.join(file), text)?;
    }
    let mut args = vec!["rebase", "--interactive", "--autostash"];
    match base {
        Some(base) => args.push(base),
        None => args.push("--root"),
    }
    let editor = sequence_editor();
    repo.run_env(&args, &[("GIT_SEQUENCE_EDITOR", editor.as_str())], None)
}

/// The commits from `hash` to HEAD, oldest first, and whether merges were left out; refused
/// when `hash` is not in the history of HEAD.
pub fn commits(repo: &Repo, hash: &str, root: bool) -> Result<(Vec<Entry>, bool)> {
    if repo
        .read(&["merge-base", "--is-ancestor", hash, "HEAD"])
        .is_err()
    {
        bail!(tr!("git.rebase_not_ancestor"));
    }
    let range = format!("{hash}^..HEAD");
    let mut args = vec![
        "log",
        "--reverse",
        "--topo-order",
        "--format=%H%x1f%P%x1f%s%x1f%B%x1e",
    ];
    args.push(if root { "HEAD" } else { &range });
    Ok(parse_commits(&repo.read(&args)?))
}

// ---- Cherry-pick of some of the changes of a commit -----------------------------------------

/// Lines of context around a change in a patch.
const CONTEXT: usize = 3;

/// The lines of a text, their ends kept, a line without one at the end marked as git marks it.
fn patch_line(out: &mut String, sign: char, line: &str) {
    out.push(sign);
    out.push_str(line);
    if !line.ends_with('\n') {
        out.push_str("\n\\ No newline at end of file\n");
    }
}

/// A patch of `path` that makes `old` into `old` with the `hunks` of a diff of it (from
/// [`super::diff::hunks`]) that are `chosen`: what `git apply` takes to bring some of the
/// changes of a commit. Empty when none is chosen.
pub fn patch(path: &str, old: &str, hunks: &[Hunk], chosen: &[bool]) -> String {
    let normalized = old.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split_inclusive('\n').collect();
    let picked: Vec<&Hunk> = hunks
        .iter()
        .zip(chosen)
        .filter(|(_, on)| **on)
        .map(|(h, _)| h)
        .collect();
    if picked.is_empty() {
        return String::new();
    }
    // The hunks whose contexts touch are one hunk of the patch.
    let mut groups: Vec<Vec<&Hunk>> = Vec::new();
    for hunk in picked {
        match groups.last_mut() {
            Some(group)
                if group
                    .last()
                    .is_some_and(|h| h.old.end + 2 * CONTEXT >= hunk.old.start) =>
            {
                group.push(hunk)
            }
            _ => groups.push(vec![hunk]),
        }
    }
    let mut out = format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n");
    // Lines added minus lines removed by the groups before.
    let mut shift: isize = 0;
    for group in groups {
        let start = group[0].old.start.saturating_sub(CONTEXT);
        let end = (group[group.len() - 1].old.end + CONTEXT).min(lines.len());
        let mut body = String::new();
        let (mut removed, mut added) = (0, 0);
        let mut at = start;
        for hunk in &group {
            for line in &lines[at..hunk.old.start] {
                patch_line(&mut body, ' ', line);
            }
            for line in hunk.before.split_inclusive('\n') {
                patch_line(&mut body, '-', line);
                removed += 1;
            }
            for line in hunk.after.split_inclusive('\n') {
                patch_line(&mut body, '+', line);
                added += 1;
            }
            at = hunk.old.end;
        }
        for line in &lines[at.min(end)..end] {
            patch_line(&mut body, ' ', line);
        }
        let old_count = end - start;
        let new_count = old_count + added - removed;
        let old_start = if old_count == 0 { start } else { start + 1 };
        let new_first = (start as isize + shift) as usize;
        let new_start = if new_count == 0 {
            new_first
        } else {
            new_first + 1
        };
        out.push_str(&format!(
            "@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
        ));
        out.push_str(&body);
        shift += added as isize - removed as isize;
    }
    out
}

/// Applies a patch of [`patch`] to the working tree.
pub fn apply(repo: &Repo, patch: &str) -> Result<String> {
    repo.run_env(
        &["apply", "--ignore-whitespace", "--whitespace=nowarn", "-"],
        &[],
        Some(patch.as_bytes().to_vec()),
    )
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/git/rebase/tests.rs"]
mod tests;
