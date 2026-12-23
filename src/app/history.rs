//! Local History: a copy of a file each time it is saved (and before another program changes it),
//! kept in the data folder of Atelier, to go back to an earlier version after the editor is
//! closed. The copies of a file are in a folder of their own, one text file per version named
//! after the time it was made, and `path.txt`, the path of the file, for the history of a folder
//! or of the project ([`changes_under`]). The labels of a project ([`put_label`]) are in a file
//! of the folder of the project.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

/// Versions kept for a file; the oldest go first.
const MAX_VERSIONS: usize = 60;
/// Files bigger than this are not kept.
const MAX_SIZE: usize = 5 * 1024 * 1024;

/// A saved version of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub path: PathBuf,
    /// Milliseconds since 1970.
    pub at: u64,
    pub size: u64,
}

/// A name for a path that stays the same from one run to the next.
fn name_of(path: &Path) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in path.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

fn folder(base: &Path, root: &Path, file: &Path) -> PathBuf {
    base.join("history").join(name_of(root)).join(name_of(file))
}

/// The versions of `file`, the latest first.
pub fn list(base: &Path, root: &Path, file: &Path) -> Vec<Version> {
    let Ok(entries) = fs::read_dir(folder(base, root, file)) else {
        return Vec::new();
    };
    let mut versions: Vec<Version> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let at = path.file_stem()?.to_str()?.parse().ok()?;
            Some(Version {
                at,
                size: entry.metadata().ok()?.len(),
                path,
            })
        })
        .collect();
    versions.sort_by_key(|v| std::cmp::Reverse(v.at));
    versions
}

/// Keeps `text` as the latest version of `file`, unless it is the one already kept.
pub fn record(base: &Path, root: &Path, file: &Path, text: &str) {
    if text.len() > MAX_SIZE {
        return;
    }
    let versions = list(base, root, file);
    if versions
        .first()
        .and_then(|v| fs::read_to_string(&v.path).ok())
        .is_some_and(|last| last == text)
    {
        return;
    }
    let dir = folder(base, root, file);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    // The folder is named after a hash: the path is kept beside the versions, for the history
    // of a folder. Folders made before have none and stay out of it.
    let named = dir.join(PATH_FILE);
    if !named.exists() {
        let _ = fs::write(&named, file.to_string_lossy().as_bytes());
    }
    let now = now_ms();
    // Two versions in one millisecond would share a name.
    let at = versions.first().map_or(now, |v| now.max(v.at + 1));
    if fs::write(dir.join(format!("{at}.txt")), text).is_err() {
        return;
    }
    for old in versions.iter().skip(MAX_VERSIONS - 1) {
        let _ = fs::remove_file(&old.path);
    }
}

/// The file, in the folder of the versions of a file, that holds the path of that file.
const PATH_FILE: &str = "path.txt";
/// The file, in the folder of a project, that holds its labels: a line `<time>\t<name>` each.
const LABELS_FILE: &str = "labels.txt";

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

fn project_folder(base: &Path, root: &Path) -> PathBuf {
    base.join("history").join(name_of(root))
}

/// What a change of the history of a folder did to its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The first version kept of the file (older ones were not dropped to make room).
    Created,
    Changed,
    /// The last version kept of a file that is no longer on disk.
    Deleted,
}

/// A version of a file in the history of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub file: PathBuf,
    pub version: Version,
    /// The version kept before this one, to show what it changed.
    pub previous: Option<PathBuf>,
    pub kind: Kind,
}

/// The versions of the files of the project that are `folder` or under it (the whole project
/// when it is the root), the latest first.
pub fn changes_under(base: &Path, root: &Path, folder: &Path) -> Vec<Change> {
    let Ok(entries) = fs::read_dir(project_folder(base, root)) else {
        return Vec::new();
    };
    let mut changes = Vec::new();
    for entry in entries.filter_map(Result::ok) {
        let Ok(named) = fs::read_to_string(entry.path().join(PATH_FILE)) else {
            continue;
        };
        let file = PathBuf::from(named.trim_end_matches(['\n', '\r']));
        if !file.starts_with(folder) {
            continue;
        }
        let versions = list(base, root, &file);
        let full = versions.len() >= MAX_VERSIONS;
        let gone = !file.exists();
        for (i, version) in versions.iter().enumerate() {
            let previous = versions.get(i + 1).map(|v| v.path.clone());
            let kind = match (i, previous.is_some()) {
                (0, _) if gone => Kind::Deleted,
                (_, false) if !full => Kind::Created,
                _ => Kind::Changed,
            };
            changes.push(Change {
                file: file.clone(),
                version: version.clone(),
                previous,
                kind,
            });
        }
    }
    changes.sort_by_key(|c| std::cmp::Reverse(c.version.at));
    changes
}

/// A name put on the state of the project at a time, shown in its history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Label {
    pub at: u64,
    pub name: String,
}

/// Puts the label `name` on the project now.
pub fn put_label(base: &Path, root: &Path, name: &str) {
    let name: String = name
        .trim()
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if name.is_empty() {
        return;
    }
    let dir = project_folder(base, root);
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let at = labels(base, root)
        .first()
        .map_or(now_ms(), |l| now_ms().max(l.at + 1));
    let line = format!("{at}\t{name}\n");
    use std::io::Write;
    if let Ok(mut file) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(LABELS_FILE))
    {
        let _ = file.write_all(line.as_bytes());
    }
}

/// The labels of the project, the latest first.
pub fn labels(base: &Path, root: &Path) -> Vec<Label> {
    let Ok(text) = fs::read_to_string(project_folder(base, root).join(LABELS_FILE)) else {
        return Vec::new();
    };
    let mut labels: Vec<Label> = text
        .lines()
        .filter_map(|line| {
            let (at, name) = line.split_once('\t')?;
            Some(Label {
                at: at.parse().ok()?,
                name: name.to_string(),
            })
        })
        .collect();
    labels.sort_by_key(|l| std::cmp::Reverse(l.at));
    labels
}

/// A row of a history list: a version of a file, or a label at its time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Entry {
    Change(Change),
    Label(Label),
}

impl Entry {
    pub fn at(&self) -> u64 {
        match self {
            Entry::Change(c) => c.version.at,
            Entry::Label(l) => l.at,
        }
    }
}

/// The changes and the labels in one list, the latest first, keeping those that `filter`
/// matches (the path of the file under `root` or the name of the label, case ignored).
pub fn timeline(changes: &[Change], labels: &[Label], root: &Path, filter: &str) -> Vec<Entry> {
    let filter = filter.trim().to_lowercase();
    let mut entries: Vec<Entry> = changes
        .iter()
        .filter(|c| filter.is_empty() || relative(root, &c.file).to_lowercase().contains(&filter))
        .cloned()
        .map(Entry::Change)
        .chain(
            labels
                .iter()
                .filter(|l| filter.is_empty() || l.name.to_lowercase().contains(&filter))
                .cloned()
                .map(Entry::Label),
        )
        .collect();
    // At the same time, the change goes above the label: it came after it.
    entries.sort_by_key(|e| (std::cmp::Reverse(e.at()), matches!(e, Entry::Label(_))));
    entries
}

/// The path of `file` under `root`, with `/`, or the whole path out of it.
pub fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

/// Writes `version` back as `file`, made again with its folders if it was deleted. What the
/// file holds now is kept as a version first, so the restore can be undone the same way.
pub fn restore(base: &Path, root: &Path, version: &Path, file: &Path) -> std::io::Result<()> {
    let text = fs::read_to_string(version)?;
    if let Ok(now) = fs::read_to_string(file) {
        record(base, root, file, &now);
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(file, &text)?;
    record(base, root, file, &text);
    Ok(())
}

/// The lines added and removed to go from `old` to `new`.
pub fn changes(old: &str, new: &str) -> (usize, usize) {
    let diff = similar::TextDiff::from_lines(old, new);
    let (mut added, mut removed) = (0, 0);
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Insert => added += 1,
            similar::ChangeTag::Delete => removed += 1,
            similar::ChangeTag::Equal => {}
        }
    }
    (added, removed)
}

/// A saved version set against the text now, in the window that offers to restore it.
pub struct Comparison {
    pub version: PathBuf,
    pub when: String,
    pub rows: Vec<Row>,
}

/// A line of the comparison of two texts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Same(usize, String),
    Added(usize, String),
    Removed(usize, String),
    /// Lines left out between two groups of changes.
    Skipped(usize),
}

/// How many unchanged lines are kept around a change.
const CONTEXT: usize = 3;

/// The changes that go from `old` to `new`, with a few lines around each. The numbers are
/// 1-based: the line of `old` for a removed one, of `new` for the others.
pub fn compare(old: &str, new: &str) -> Vec<Row> {
    let diff = similar::TextDiff::from_lines(old, new);
    let mut rows = Vec::new();
    let mut last_end = 0;
    for group in diff.grouped_ops(CONTEXT) {
        let start = group.first().map_or(0, |op| op.new_range().start);
        if start > last_end && !rows.is_empty() {
            rows.push(Row::Skipped(start - last_end));
        }
        for op in &group {
            for change in diff.iter_changes(op) {
                let text = change.value().trim_end_matches(['\n', '\r']).to_string();
                rows.push(match change.tag() {
                    similar::ChangeTag::Equal => {
                        Row::Same(change.new_index().unwrap_or(0) + 1, text)
                    }
                    similar::ChangeTag::Insert => {
                        Row::Added(change.new_index().unwrap_or(0) + 1, text)
                    }
                    similar::ChangeTag::Delete => {
                        Row::Removed(change.old_index().unwrap_or(0) + 1, text)
                    }
                });
            }
        }
        last_end = group.last().map_or(0, |op| op.new_range().end);
    }
    rows
}

#[cfg(test)]
#[path = "../../test/app/history/tests.rs"]
mod tests;
