//! The results of the last run, and the tree they are shown in.

use super::report::{Case, Status};
use std::{
    collections::{HashMap, HashSet},
    path::PathBuf,
    time::{Duration, Instant},
};

/// Lines of output kept: the first ones go past that, a test may print without end.
const MAX_LINES: usize = 50_000;

/// What a run gave so far.
pub struct Results {
    pub title: String,
    pub cases: Vec<Case>,
    index: HashMap<Vec<String>, usize>,
    pub lines: Vec<String>,
    /// The tests announced, for the runners that tell.
    pub total: usize,
    /// The folder of the run.
    pub dir: PathBuf,
    started: Instant,
    /// How long it took, once over.
    pub took: Option<Duration>,
    pub code: Option<i32>,
    pub stopped: bool,
    /// Why there was no run.
    pub error: Option<String>,
    /// Goes up with every change of the cases.
    pub revision: u64,
}

impl Results {
    pub fn new(title: String) -> Self {
        Self {
            title,
            cases: Vec::new(),
            index: HashMap::new(),
            lines: Vec::new(),
            total: 0,
            dir: PathBuf::new(),
            started: Instant::now(),
            took: None,
            code: None,
            stopped: false,
            error: None,
            revision: 0,
        }
    }

    pub fn running(&self) -> bool {
        self.took.is_none()
    }

    pub fn elapsed(&self) -> Duration {
        self.took.unwrap_or_else(|| self.started.elapsed())
    }

    pub fn end(&mut self) {
        self.took = Some(self.started.elapsed());
        self.revision += 1;
    }

    pub fn line(&mut self, line: String) {
        if self.lines.len() >= MAX_LINES {
            self.lines.drain(..MAX_LINES / 10);
        }
        self.lines.push(line);
    }

    /// Adds a case, or completes the one already there: a runner tells a failure first, and
    /// why at the end.
    pub fn add(&mut self, case: Case) {
        self.revision += 1;
        match self.index.get(&case.shown) {
            Some(&at) => {
                let known = &mut self.cases[at];
                known.status = case.status;
                if !case.message.is_empty() {
                    known.message = case.message;
                }
                known.seconds = case.seconds.or(known.seconds);
                known.line = case.line.or(known.line);
                known.file = case.file.or(known.file.take());
            }
            None => {
                self.index.insert(case.shown.clone(), self.cases.len());
                self.cases.push(case);
            }
        }
    }

    pub fn count(&self, status: Status) -> usize {
        self.cases.iter().filter(|c| c.status == status).count()
    }
}

/// A line of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub key: Vec<String>,
    pub depth: usize,
    pub status: Status,
    pub seconds: f64,
    /// Its place in [`Results::cases`], for a test.
    pub case: Option<usize>,
    /// Some for a group: whether it is open.
    pub open: Option<bool>,
}

impl Row {
    pub fn name(&self) -> &str {
        self.key.last().map_or("", String::as_str)
    }
}

/// What the tree shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Filter {
    pub hide_passed: bool,
    pub hide_skipped: bool,
    /// The groups the user opened or closed, against [`open_by_default`].
    pub toggled: HashSet<Vec<String>>,
}

struct Node {
    status: Status,
    seconds: f64,
    case: Option<usize>,
    children: Vec<Vec<String>>,
}

/// A group with a failure is open; the others are in a small run only.
fn open_by_default(status: Status, cases: usize) -> bool {
    status == Status::Failed || cases <= 40
}

/// The groups and the tests, in the order they came.
pub fn rows(cases: &[Case], filter: &Filter) -> Vec<Row> {
    let mut nodes: HashMap<Vec<String>, Node> = HashMap::new();
    let mut top: Vec<Vec<String>> = Vec::new();
    for (index, case) in cases.iter().enumerate() {
        match case.status {
            Status::Passed if filter.hide_passed => continue,
            Status::Skipped if filter.hide_skipped => continue,
            _ => {}
        }
        for depth in 1..=case.shown.len() {
            let key = &case.shown[..depth];
            if !nodes.contains_key(key) {
                match depth {
                    1 => top.push(key.to_vec()),
                    _ => {
                        if let Some(parent) = nodes.get_mut(&key[..depth - 1]) {
                            parent.children.push(key.to_vec());
                        }
                    }
                }
                nodes.insert(
                    key.to_vec(),
                    Node {
                        status: case.status,
                        seconds: 0.0,
                        case: None,
                        children: Vec::new(),
                    },
                );
            }
            if let Some(node) = nodes.get_mut(key) {
                node.status = worst(node.status, case.status);
                node.seconds += case.seconds.unwrap_or(0.0);
                if depth == case.shown.len() {
                    node.case = Some(index);
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut left: Vec<Vec<String>> = top.into_iter().rev().collect();
    while let Some(key) = left.pop() {
        let Some(node) = nodes.get(&key) else {
            continue;
        };
        let open = (!node.children.is_empty())
            .then(|| open_by_default(node.status, cases.len()) != filter.toggled.contains(&key));
        if open == Some(true) {
            left.extend(node.children.iter().rev().cloned());
        }
        out.push(Row {
            depth: key.len() - 1,
            status: node.status,
            seconds: node.seconds,
            case: node.case,
            open,
            key,
        });
    }
    out
}

/// The groups to toggle so that they are all open, or all closed.
pub fn toggled(cases: &[Case], filter: &Filter, open: bool) -> HashSet<Vec<String>> {
    // With the groups open, every one of them is in the rows.
    let mut filter = filter.clone();
    loop {
        let closed: Vec<Vec<String>> = rows(cases, &filter)
            .into_iter()
            .filter(|r| r.open == Some(false))
            .map(|r| r.key)
            .collect();
        if closed.is_empty() {
            break;
        }
        for key in closed {
            if !filter.toggled.remove(&key) {
                filter.toggled.insert(key);
            }
        }
    }
    if !open {
        for row in rows(cases, &filter)
            .into_iter()
            .filter(|r| r.open.is_some())
        {
            if !filter.toggled.remove(&row.key) {
                filter.toggled.insert(row.key);
            }
        }
    }
    filter.toggled
}

/// The status of a group: a failure first, then a success, skipped when all are.
pub fn worst(a: Status, b: Status) -> Status {
    match (a, b) {
        (Status::Failed, _) | (_, Status::Failed) => Status::Failed,
        (Status::Passed, _) | (_, Status::Passed) => Status::Passed,
        _ => Status::Skipped,
    }
}

#[cfg(test)]
#[path = "../../../test/features/testing/results_tests.rs"]
mod tests;
