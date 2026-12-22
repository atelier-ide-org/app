//! What a coverage run measured, file by file, and its sums by folder for the Coverage window.

use crate::plugins::builtin::{CoverMark, CoverState};
use crate::plugins::builtins::mcp::quality::lcov::{Coverage, FileCov};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
};

/// The lines and branches of a file or a folder, and how many of them ran.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub lines: usize,
    pub covered: usize,
    pub branches: usize,
    pub taken: usize,
}

impl Stats {
    pub fn of(file: &FileCov) -> Self {
        Self {
            lines: file.lines.len(),
            covered: file.lines.values().filter(|h| **h > 0).count(),
            branches: file.branches.len(),
            taken: file.branches.iter().filter(|(_, t)| *t).count(),
        }
    }

    pub fn add(&mut self, other: Stats) {
        self.lines += other.lines;
        self.covered += other.covered;
        self.branches += other.branches;
        self.taken += other.taken;
    }

    /// The share of the lines that ran, 0 to 100; none without lines.
    pub fn line_percent(&self) -> Option<f64> {
        percent(self.covered, self.lines)
    }

    pub fn branch_percent(&self) -> Option<f64> {
        percent(self.taken, self.branches)
    }
}

fn percent(part: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| part as f64 * 100.0 / total as f64)
}

/// `87%`, rounded down so that 99.6 does not read as everything.
pub fn shown(percent: Option<f64>) -> String {
    match percent {
        Some(p) => format!("{}%", p.floor() as u64),
        None => "–".into(),
    }
}

/// The color of a share of lines that ran, as the Coverage window shows it: green from 80%,
/// yellow from 50%, red under; none without lines.
pub fn percent_color(percent: Option<f64>) -> Option<eframe::egui::Color32> {
    Some(match percent? {
        p if p >= 80.0 => CoverState::Covered.color(),
        p if p >= 50.0 => CoverState::Partial.color(),
        _ => CoverState::Uncovered.color(),
    })
}

/// The key of a path in [`Labels`]: as the IDE shows it, without case on Windows.
pub fn label_key(path: &Path) -> String {
    let path = crate::project::simplify(path)
        .to_string_lossy()
        .into_owned();
    match cfg!(windows) {
        true => path.to_lowercase().replace('/', "\\"),
        false => path,
    }
}

/// What the project tree shows after the names: the stats of each file of a report and of each
/// folder above one, by [`label_key`], computed once per report so that a row is a lookup.
#[derive(Default)]
pub struct Labels(HashMap<String, Stats>);

impl Labels {
    pub fn new(report: &Report) -> Self {
        let mut map: HashMap<String, Stats> = HashMap::new();
        for (path, file) in &report.files {
            let stats = Stats::of(file);
            map.entry(label_key(path)).or_default().add(stats);
            for folder in path.ancestors().skip(1) {
                if folder.as_os_str().is_empty() {
                    break;
                }
                map.entry(label_key(folder)).or_default().add(stats);
            }
        }
        Self(map)
    }

    /// `87%` and its color, for a file or folder the report measured.
    pub fn get(&self, path: &Path) -> Option<(String, eframe::egui::Color32)> {
        let stats = self.0.get(&label_key(path))?;
        let percent = stats.line_percent();
        Some((shown(percent), percent_color(percent)?))
    }
}

/// A coverage report, its files by path.
#[derive(Default)]
pub struct Report {
    /// What ran: the tests or the configuration.
    pub title: String,
    pub files: BTreeMap<PathBuf, FileCov>,
}

impl Report {
    /// The files of a report, with the paths of Windows as the IDE shows them.
    pub fn new(title: String, coverage: &Coverage) -> Self {
        let files = coverage
            .files()
            .map(|(path, file)| (crate::project::simplify(path), file.clone()))
            .collect();
        Self { title, files }
    }

    pub fn total(&self) -> Stats {
        let mut total = Stats::default();
        for file in self.files.values() {
            total.add(Stats::of(file));
        }
        total
    }

    /// The file of a report for a path of the editor, which may differ in case on Windows or
    /// be canonical (`\\?\C:\…`).
    pub fn find(&self, path: &Path) -> Option<&FileCov> {
        let path = crate::project::simplify(path);
        if let Some(file) = self.files.get(&path) {
            return Some(file);
        }
        if cfg!(windows) {
            let lower = path.to_string_lossy().to_lowercase().replace('/', "\\");
            return self
                .files
                .iter()
                .find(|(p, _)| p.to_string_lossy().to_lowercase().replace('/', "\\") == lower)
                .map(|(_, f)| f);
        }
        None
    }
}

/// The bars of the gutter of a file: covered, partly (a branch never taken) or not.
pub fn marks(file: &FileCov) -> Vec<CoverMark> {
    let mut branches: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
    for (line, taken) in &file.branches {
        let entry = branches.entry(*line).or_default();
        entry.1 += 1;
        if *taken {
            entry.0 += 1;
        }
    }
    file.lines
        .iter()
        .filter(|(line, _)| **line > 0)
        .map(|(line, hits)| {
            let partial = branches.get(line).is_some_and(|(t, n)| t < n);
            CoverMark {
                line: line - 1,
                state: match (*hits, partial) {
                    (0, _) => CoverState::Uncovered,
                    (_, true) => CoverState::Partial,
                    _ => CoverState::Covered,
                },
                hits: *hits,
            }
        })
        .collect()
}

/// How the window orders the entries of a folder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Name,
    /// The least covered first.
    Coverage,
}

/// A row of the tree: a folder (its path is the folder) or a file.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub depth: usize,
    pub name: String,
    pub path: PathBuf,
    pub dir: bool,
    pub stats: Stats,
}

#[derive(Default)]
struct Dir {
    stats: Stats,
    dirs: BTreeMap<String, Dir>,
    files: BTreeMap<String, Stats>,
}

/// The rows of the tree of a report: its folders (a folder with only one folder in it shares
/// its row, `src/features`) then its files, relative to `root`; what is under a collapsed
/// folder is hidden.
pub fn rows(report: &Report, root: &Path, collapsed: &HashSet<PathBuf>, sort: Sort) -> Vec<Row> {
    let root = crate::project::simplify(root);
    let mut top = Dir::default();
    for (path, file) in &report.files {
        let stats = Stats::of(file);
        let rel = path.strip_prefix(&root).unwrap_or(path);
        let parts: Vec<String> = rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy().into_owned())
            .collect();
        let Some((name, folders)) = parts.split_last() else {
            continue;
        };
        let mut dir = &mut top;
        dir.stats.add(stats);
        for folder in folders {
            dir = dir.dirs.entry(folder.clone()).or_default();
            dir.stats.add(stats);
        }
        dir.files.insert(name.clone(), stats);
    }
    let mut out = Vec::new();
    flatten(&top, &root, 0, collapsed, sort, &mut out);
    out
}

fn order<T>(items: &mut [(String, T)], stats: impl Fn(&T) -> Stats, sort: Sort) {
    if sort == Sort::Coverage {
        items.sort_by(|a, b| {
            let (pa, pb) = (stats(&a.1).line_percent(), stats(&b.1).line_percent());
            pa.unwrap_or(101.0)
                .total_cmp(&pb.unwrap_or(101.0))
                .then_with(|| a.0.cmp(&b.0))
        });
    }
}

fn flatten(
    dir: &Dir,
    path: &Path,
    depth: usize,
    collapsed: &HashSet<PathBuf>,
    sort: Sort,
    out: &mut Vec<Row>,
) {
    let mut dirs: Vec<(String, &Dir)> = dir.dirs.iter().map(|(n, d)| (n.clone(), d)).collect();
    order(&mut dirs, |d| d.stats, sort);
    for (name, mut sub) in dirs {
        let mut name = name;
        let mut at = path.join(&name);
        while sub.files.is_empty() && sub.dirs.len() == 1 {
            let (next, inner) = sub.dirs.iter().next().expect("one folder");
            name = format!("{name}/{next}");
            at = at.join(next);
            sub = inner;
        }
        out.push(Row {
            depth,
            name,
            path: at.clone(),
            dir: true,
            stats: sub.stats,
        });
        if !collapsed.contains(&at) {
            flatten(sub, &at, depth + 1, collapsed, sort, out);
        }
    }
    let mut files: Vec<(String, Stats)> = dir.files.iter().map(|(n, s)| (n.clone(), *s)).collect();
    order(&mut files, |s| *s, sort);
    for (name, stats) in files {
        out.push(Row {
            depth,
            path: path.join(&name),
            name,
            dir: false,
            stats,
        });
    }
}

#[cfg(test)]
#[path = "../../../test/features/coverage/model_tests.rs"]
mod tests;
