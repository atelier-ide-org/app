//! The breakpoints of the project: the lines of each file the program stops at, with their
//! condition, hit count or message, kept for the project in the data folder of Atelier, as the
//! bookmarks are. A breakpoint remembers the text of its line, so that it follows the line when
//! code is added above it.

use super::model::Breakpoint;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    hash::BuildHasher,
    path::{Path, PathBuf},
};

/// How far from its line a breakpoint looks for its text again.
const SEARCH: usize = 300;

/// A breakpoint, as it is written in the file of the project.
#[derive(Serialize, Deserialize)]
struct Saved {
    path: PathBuf,
    /// The line (0-based) and what the breakpoint does there.
    #[serde(flatten)]
    breakpoint: Breakpoint,
    /// The line, trimmed.
    text: String,
}

#[derive(Default)]
pub struct Breakpoints {
    /// The breakpoints of each file (simplified path), sorted by line. No file without one.
    files: HashMap<PathBuf, Vec<Breakpoint>>,
    /// The trimmed text of the line of each breakpoint, in the order of `files`; empty until the
    /// text of the document was seen.
    texts: HashMap<PathBuf, Vec<String>>,
    /// The text each document had when its breakpoints last followed it.
    seen: HashMap<PathBuf, u64>,
    /// Where they are kept; nowhere without one.
    file: Option<PathBuf>,
}

/// The file of the project `root` in the folder `folder` of `base`, the data folder.
pub fn file_of(base: &Path, folder: &str, root: &Path) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in root.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    base.join(folder).join(format!("{hash:016x}.json"))
}

impl Breakpoints {
    /// The breakpoints of the project `root`, as they were left; `base` is the data folder.
    pub fn load(base: &Path, root: &Path) -> Self {
        let file = file_of(base, "breakpoints", root);
        let mut saved: Vec<Saved> = fs::read_to_string(&file)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        let place = |s: &Saved| (s.path.clone(), s.breakpoint.line);
        saved.sort_by_key(place);
        saved.dedup_by(|a, b| place(a) == place(b));
        let mut all = Self {
            file: Some(file),
            ..Self::default()
        };
        for one in saved {
            let path = crate::project::simplify(&one.path);
            all.files
                .entry(path.clone())
                .or_default()
                .push(one.breakpoint);
            all.texts.entry(path).or_default().push(one.text);
        }
        all
    }

    fn save(&self) {
        let Some(file) = &self.file else {
            return;
        };
        let mut saved: Vec<Saved> = (self.files.iter())
            .flat_map(|(path, breakpoints)| {
                let texts = self.texts.get(path);
                breakpoints
                    .iter()
                    .enumerate()
                    .map(move |(at, breakpoint)| Saved {
                        path: path.clone(),
                        breakpoint: breakpoint.clone(),
                        text: texts.and_then(|t| t.get(at)).cloned().unwrap_or_default(),
                    })
            })
            .collect();
        saved.sort_by(|a, b| (&a.path, a.breakpoint.line).cmp(&(&b.path, b.breakpoint.line)));
        if let Some(dir) = file.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string_pretty(&saved) {
            let _ = fs::write(file, text);
        }
    }

    /// Sets the breakpoint of `line` of `path`, or removes it. Whether there is one now.
    pub fn toggle(&mut self, path: &Path, line: usize) -> bool {
        let lines = self.files.entry(path.to_path_buf()).or_default();
        let texts = self.texts.entry(path.to_path_buf()).or_default();
        texts.resize(lines.len(), String::new());
        let set = match lines.binary_search_by_key(&line, |b| b.line) {
            Ok(at) => {
                lines.remove(at);
                texts.remove(at);
                false
            }
            Err(at) => {
                lines.insert(at, Breakpoint::at(line));
                texts.insert(at, String::new());
                true
            }
        };
        if lines.is_empty() {
            self.files.remove(path);
            self.texts.remove(path);
        }
        // The text of the new one is read the next time the document is seen.
        self.seen.remove(path);
        self.save();
        set
    }

    /// The lines of `path` that have a breakpoint, sorted.
    #[cfg(test)]
    pub fn lines(&self, path: &Path) -> Vec<usize> {
        self.get(path).iter().map(|b| b.line).collect()
    }

    /// The breakpoints of `path`, sorted by line.
    pub fn get(&self, path: &Path) -> &[Breakpoint] {
        self.files.get(path).map_or(&[], Vec::as_slice)
    }

    /// The breakpoint of a line of `path`.
    pub fn at(&self, path: &Path, line: usize) -> Option<&Breakpoint> {
        self.get(path).iter().find(|b| b.line == line)
    }

    pub fn all(&self) -> &HashMap<PathBuf, Vec<Breakpoint>> {
        &self.files
    }

    /// Gives the breakpoint of its line the condition, hit count and message of `breakpoint`;
    /// it is set when the line had none. Whether anything changed.
    pub fn update(&mut self, path: &Path, breakpoint: Breakpoint) -> bool {
        if self.at(path, breakpoint.line) == Some(&breakpoint) {
            return false;
        }
        if self.at(path, breakpoint.line).is_none() {
            self.toggle(path, breakpoint.line);
        }
        let Some(found) = (self.files.get_mut(path))
            .and_then(|all| all.iter_mut().find(|b| b.line == breakpoint.line))
        else {
            return false;
        };
        *found = breakpoint;
        self.save();
        true
    }

    /// Turns the breakpoint of `line` of `path` on or off, keeping its settings. Whether it
    /// changed.
    pub fn set_enabled(&mut self, path: &Path, line: usize, enabled: bool) -> bool {
        let Some(found) = (self.files.get_mut(path))
            .and_then(|all| all.iter_mut().find(|b| b.line == line))
            .filter(|b| b.disabled == enabled)
        else {
            return false;
        };
        found.disabled = !enabled;
        self.save();
        true
    }

    /// The breakpoints of `path` that are on: those the adapter is told of.
    pub fn enabled(&self, path: &Path) -> Vec<Breakpoint> {
        enabled(self.get(path))
    }

    /// The breakpoints that are on, of every file.
    pub fn all_enabled(&self) -> HashMap<PathBuf, Vec<Breakpoint>> {
        (self.files.iter())
            .map(|(path, all)| (path.clone(), enabled(all)))
            .filter(|(_, all)| !all.is_empty())
            .collect()
    }

    /// Moves the breakpoints of `path` to the lines their text is on now, `text` being the
    /// document: the nearest line that has it. Nothing is read again while the text is the
    /// same. Whether any moved.
    pub fn follow(&mut self, path: &Path, text: &str) -> bool {
        let Some(lines) = self.files.get_mut(path) else {
            return false;
        };
        let hash = foldhash::fast::FixedState::with_seed(0).hash_one(text);
        if self.seen.get(path) == Some(&hash) {
            return false;
        }
        self.seen.insert(path.to_path_buf(), hash);
        let texts = self.texts.entry(path.to_path_buf()).or_default();
        texts.resize(lines.len(), String::new());
        let now: Vec<&str> = text.lines().map(str::trim).collect();
        let (mut moved, mut learnt) = (false, false);
        for (breakpoint, known) in lines.iter_mut().zip(texts.iter_mut()) {
            let line = &mut breakpoint.line;
            let here = now.get(*line).copied();
            if here == Some(known.as_str()) {
                continue;
            }
            let nearest = (!known.is_empty())
                .then(|| {
                    (1..=SEARCH).find_map(|d| {
                        [line.checked_sub(d), Some(*line + d)]
                            .into_iter()
                            .flatten()
                            .find(|&l| now.get(l).copied() == Some(known.as_str()))
                    })
                })
                .flatten();
            match (nearest, here) {
                (Some(found), _) => {
                    *line = found;
                    moved = true;
                }
                // The line itself was written again, or its text was not known yet.
                (None, Some(here)) => {
                    *known = here.to_string();
                    learnt = true;
                }
                (None, None) => {}
            }
        }
        if moved {
            let mut pairs: Vec<(Breakpoint, String)> =
                lines.drain(..).zip(std::mem::take(texts)).collect();
            pairs.sort_by_key(|(breakpoint, _)| breakpoint.line);
            pairs.dedup_by_key(|(breakpoint, _)| breakpoint.line);
            (*lines, *texts) = pairs.into_iter().unzip();
        }
        if moved || learnt {
            self.save();
        }
        moved
    }
}

/// Those of `all` that are on.
fn enabled(all: &[Breakpoint]) -> Vec<Breakpoint> {
    all.iter().filter(|b| !b.disabled).cloned().collect()
}

#[cfg(test)]
#[path = "../../../test/features/debugging/breakpoints_tests.rs"]
mod tests;
