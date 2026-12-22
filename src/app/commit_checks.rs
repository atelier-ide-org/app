//! The checks of a commit that change the code, as IntelliJ's "Before Commit" options: Cleanup
//! (the fixes the language servers mark as safe), Optimize Imports and Reformat Code on the files
//! the commit takes whole, made in the background on their saved text; and the fixes of the
//! problems the analysis before a commit lists (Fix, Fix All).

use super::{Ide, doc_key};
use crate::{
    languages::{DocRef, Oneshot, Service, TextEdit, fixes, format},
    plugins::builtin::{CommitChecks, ProblemFix},
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

/// How long a step waits for a language server.
const WAIT: Duration = Duration::from_secs(10);

/// The versions given to the language service for the text of an open document while the
/// checks change it, far above those of its editor.
const CHECK_VERSIONS: u64 = 1 << 40;

/// A file to check: its document for the language service, and its text when the work began.
struct Target {
    doc: DocRef,
    path: PathBuf,
    text: String,
    version: u64,
    open: bool,
}

/// A file the checks changed: the text they were made on, and the new one.
pub(super) struct Changed {
    path: PathBuf,
    before: String,
    after: String,
}

/// A hash of a text: edits are applied only to the text they were made for.
pub fn stamp(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// Waits for an answer, [`WAIT`] at most.
fn wait<T>(answer: Oneshot<T>) -> Option<T> {
    let started = Instant::now();
    loop {
        if let Some(value) = answer.take() {
            return Some(value);
        }
        if started.elapsed() > WAIT {
            return None;
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// The text of a file after the checks: the safe fixes first (they are for the problems of the
/// text as it is), then the imports, then the format; each step on the text of the one before.
fn check_file(service: &Service, target: &Target, checks: CommitChecks) -> String {
    let mut text = target.text.clone();
    let mut version = target.version;
    let mut apply = |text: &mut String, edits: Vec<TextEdit>| {
        if edits.is_empty() {
            return;
        }
        *text = format::apply(text, &edits);
        version += 1;
        service.update(&target.doc, text, version);
    };
    if checks.cleanup
        && let Some(found) = wait(service.safe_fixes(&target.doc, &text))
    {
        apply(&mut text, fixes::select(&found));
    }
    if checks.optimize_imports
        && let Some(Ok(edits)) = wait(service.organize_imports(&target.doc, &text))
    {
        apply(&mut text, edits);
    }
    if checks.reformat
        && service.formats(&target.doc.language)
        && let Some(Ok(edits)) = wait(service.format(&target.doc, &text))
    {
        apply(&mut text, edits);
    }
    text
}

/// The safe fixes of a file, for the analysis before a commit.
fn fixes_of(service: &Service, target: &Target) -> Vec<ProblemFix> {
    let found = wait(service.safe_fixes(&target.doc, &target.text)).unwrap_or_default();
    let stamp = stamp(&target.text);
    found
        .into_iter()
        .filter(|fix| !fix.edits.is_empty())
        .map(|fix| ProblemFix {
            path: target.path.clone(),
            line: fix.at.map(|at| {
                target.text[..at.min(target.text.len())]
                    .matches('\n')
                    .count()
            }),
            title: fix.title,
            edits: fix.edits,
            stamp,
        })
        .collect()
}

impl Ide {
    /// What the checks need of a file: an open document with its text saved, or a file read
    /// from the disk, of a language the IDE assists.
    fn check_target(&self, file: &Path) -> Option<Target> {
        let path = file.canonicalize().unwrap_or_else(|_| file.to_path_buf());
        let language = crate::project::language(&path).to_string();
        if !self.languages.assists(&Some(path.clone()), &language) {
            return None;
        }
        match self.document_of(&path) {
            Some(index) => {
                let doc = &self.documents[index];
                if doc.dirty() {
                    return None;
                }
                Some(Target {
                    doc: DocRef {
                        key: doc_key(&doc.path, index),
                        path: doc.path.clone(),
                        language: doc.language.clone(),
                    },
                    path,
                    text: doc.text.clone(),
                    version: CHECK_VERSIONS + doc.view.revision(),
                    open: true,
                })
            }
            None => Some(Target {
                doc: DocRef {
                    key: doc_key(&Some(path.clone()), 0),
                    path: Some(path.clone()),
                    language,
                },
                text: fs::read_to_string(&path).ok()?,
                path,
                version: 1,
                open: false,
            }),
        }
    }

    /// Runs `work` on each target in the background, the files that are not open shown to the
    /// language service meanwhile.
    fn in_background<T: Send + 'static>(
        &self,
        targets: Vec<Target>,
        work: impl Fn(&Service, &Target) -> Option<T> + Send + 'static,
    ) -> Oneshot<Vec<T>> {
        let service: Arc<Service> = self.languages.clone();
        let repaint = self.repaint.clone();
        let answer = Oneshot::pending();
        let slot = answer.clone();
        std::thread::spawn(move || {
            let mut out = Vec::new();
            for target in targets {
                if !target.open {
                    service.update(&target.doc, &target.text, target.version);
                }
                out.extend(work(&service, &target));
                if !target.open {
                    service.close(target.doc.key);
                }
            }
            slot.fulfill(out);
            repaint();
        });
        answer
    }

    pub(super) fn start_commit_checks(&mut self, files: &[PathBuf], checks: CommitChecks) -> bool {
        if !checks.any() || self.commit_checks.is_some() {
            return false;
        }
        let targets: Vec<Target> = files.iter().filter_map(|f| self.check_target(f)).collect();
        if targets.is_empty() {
            return false;
        }
        self.commit_checks = Some(self.in_background(targets, move |service, target| {
            let after = check_file(service, target, checks);
            (after != target.text).then(|| Changed {
                path: target.path.clone(),
                before: target.text.clone(),
                after,
            })
        }));
        self.status = tr!("commit_checks_running").into();
        true
    }

    pub(super) fn commit_checks_done(&mut self) -> Option<usize> {
        let Some(answer) = &self.commit_checks else {
            return Some(0);
        };
        let changed = answer.take()?;
        self.commit_checks = None;
        let count = changed
            .into_iter()
            .filter(|c| self.write_change(&c.path, &c.before, |_| c.after.clone()))
            .count();
        self.status = trf!("commit_checks_done", count = count);
        Some(count)
    }

    /// Changes a file whose text is still `before`: its open document, then saved, or the file.
    fn write_change(&mut self, path: &Path, before: &str, after: impl Fn(&str) -> String) -> bool {
        match self.document_of(path) {
            Some(index) => {
                let doc = &mut self.documents[index];
                if doc.text != before {
                    return false;
                }
                let edits = format::edits_between(before, &after(before));
                if edits.is_empty() {
                    return false;
                }
                doc.view.apply_ranges(&mut doc.text, &edits);
                self.save_document(index, false)
            }
            None => {
                if fs::read_to_string(path).ok().as_deref() != Some(before) {
                    return false;
                }
                let new = after(before);
                new != before && fs::write(path, new).is_ok()
            }
        }
    }

    pub(super) fn problem_fixes(&mut self, files: &[PathBuf]) -> Oneshot<Vec<ProblemFix>> {
        let targets: Vec<Target> = files.iter().filter_map(|f| self.check_target(f)).collect();
        if targets.is_empty() {
            return Oneshot::ready(Vec::new());
        }
        let answer = self.in_background(targets, |service, target| Some(fixes_of(service, target)));
        let flat = Oneshot::pending();
        let slot = flat.clone();
        std::thread::spawn(move || {
            if let Some(found) = wait(answer) {
                slot.fulfill(found.into_iter().flatten().collect());
            } else {
                slot.fulfill(Vec::new());
            }
        });
        flat
    }

    pub(super) fn apply_fixes(&mut self, fixes: Vec<ProblemFix>) -> usize {
        let mut by_file: Vec<(PathBuf, u64, Vec<fixes::SafeFix>)> = Vec::new();
        for fix in fixes {
            let safe = fixes::SafeFix {
                title: fix.title,
                edits: fix.edits,
                at: fix.line,
            };
            match by_file
                .iter_mut()
                .find(|(p, s, _)| *p == fix.path && *s == fix.stamp)
            {
                Some((_, _, list)) => list.push(safe),
                None => by_file.push((fix.path, fix.stamp, vec![safe])),
            }
        }
        let mut count = 0;
        for (path, wanted, list) in by_file {
            let edits = fixes::select(&list);
            let text = match self.document_of(&path) {
                Some(index) => Some(self.documents[index].text.clone()),
                None => fs::read_to_string(&path).ok(),
            };
            let Some(text) = text.filter(|t| stamp(t) == wanted) else {
                continue;
            };
            if self.write_change(&path, &text, |t| format::apply(t, &edits)) {
                count += 1;
            }
        }
        count
    }
}

#[cfg(test)]
#[path = "../../test/app/commit_checks/tests.rs"]
mod tests;
