//! A commit of some of the changes of a file, as IntelliJ's: the Commit tool window lists the
//! changes (hunks) of the file selected, each with its checkbox, and only the hunks checked go
//! into the commit. The working tree is not touched: the commit is made from an index of its
//! own, built from HEAD, the files checked whole and, for the others, the hunks checked. The
//! diff tab of a file of the working copy has the same checkboxes, by each change.

use super::*;
use crate::plugins::builtins::git::diff::{Hunk, Toggle};
use crate::ui as kit;
use egui::{FontId, Id, Margin, RichText, Ui, pos2};

/// Lines of a hunk shown at most, old and new together.
const SHOWN_LINES: usize = 12;

#[derive(Default)]
pub(super) struct HunkState {
    /// The hunks left out of the commit, by file and by [`Hunk::key`].
    pub(super) excluded: HashMap<String, BTreeSet<String>>,
    /// The hunks of the file selected, as of the last read: (path, hunks).
    view: Option<(String, Vec<Hunk>)>,
    /// The hunks of a file being read: its HEAD and its working copy.
    job: Option<(String, JoinHandle<Vec<Hunk>>)>,
    /// The files changed since the last read: the hunks are read again.
    pub(super) stale: bool,
}

/// A file committed in part: its path, the path HEAD has it at (renamed), and the hunks left
/// out.
#[derive(Clone, Debug)]
pub(super) struct PartialFile {
    pub(super) path: String,
    pub(super) base: Option<String>,
    pub(super) excluded: BTreeSet<String>,
}

/// True for a change that can be committed in part: a file modified, renamed or added.
pub(super) fn hunked(change: &Change) -> bool {
    match change.kind {
        Kind::Modified | Kind::Added => change.orig.is_none(),
        Kind::Renamed => true,
        _ => false,
    }
}

/// The path HEAD has the file of `change` at: its old name when it was renamed.
pub(super) fn base_of(change: &Change) -> &str {
    match (&change.kind, &change.orig) {
        (Kind::Renamed, Some(orig)) => orig,
        _ => &change.path,
    }
}

/// The hunks of the working copy of `path` compared with the file `base` of HEAD (empty when
/// HEAD has none: one hunk, the whole file), none for a binary file.
fn read_hunks_from(repo: &Repo, base: &str, path: &str) -> Vec<Hunk> {
    let old = repo.show("HEAD", base).unwrap_or_default();
    let Ok(new) = std::fs::read(repo.abs(path)) else {
        return Vec::new();
    };
    let new = String::from_utf8_lossy(&new);
    if old.contains('\0') || new.contains('\0') {
        return Vec::new();
    }
    diff::hunks(&old, &new)
}

/// Commits `add` (files that exist) and `gone` (files deleted, old names of renamed ones)
/// whole, and of each `partial` file the hunks that are not left out, through an index of its
/// own: the working tree and what is staged of the other files stay as they are. The index of
/// the repository then holds the files committed as HEAD has them, as `git commit <paths>`
/// leaves it.
pub(super) fn commit_partial(
    git: &Repo,
    args: &[&str],
    add: &[String],
    gone: &[String],
    partial: &[PartialFile],
) -> Result<String> {
    let index = git.read(&["rev-parse", "--git-path", "atelier-commit-index"])?;
    let index = index.trim().to_string();
    let env = [("GIT_INDEX_FILE", index.as_str())];
    let pathspec = ["--pathspec-from-file=-", "--pathspec-file-nul"];
    let paths = |list: &[String]| Some(list.join("\0").into_bytes());
    let result = (|| -> Result<String> {
        if git.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_ok() {
            git.run_with_env(&["read-tree", "HEAD"], &env, None)?;
        } else {
            git.run_with_env(&["read-tree", "--empty"], &env, None)?;
        }
        if !add.is_empty() {
            let mut args = vec!["add", "-A"];
            args.extend(pathspec);
            git.run_with_env(&args, &env, paths(add))?;
        }
        if !gone.is_empty() {
            let mut args = vec!["rm", "--cached", "-q", "--ignore-unmatch"];
            args.extend(pathspec);
            git.run_with_env(&args, &env, paths(gone))?;
        }
        for file in partial {
            let base = file.base.as_deref().unwrap_or(&file.path);
            let old = git.show("HEAD", base).unwrap_or_default();
            let new = std::fs::read(git.abs(&file.path))?;
            let new = String::from_utf8_lossy(&new);
            let text = diff::apply(&old, &new, |h| !file.excluded.contains(&h.key()));
            let blob = git.run_with_env(
                &["hash-object", "-w", "--no-filters", "--stdin"],
                &[],
                Some(text.into_bytes()),
            )?;
            let mode = git
                .read(&["ls-tree", "HEAD", "--", base])
                .ok()
                .and_then(|l| l.split_whitespace().next().map(str::to_string))
                .unwrap_or_else(|| "100644".into());
            let info = format!("{mode},{},{}", blob.trim(), file.path);
            git.run_with_env(&["update-index", "--add", "--cacheinfo", &info], &env, None)?;
        }
        git.run_with_env(args, &env, None)
    })();
    let file = PathBuf::from(&index);
    let _ = std::fs::remove_file(if file.is_absolute() {
        file
    } else {
        git.root.join(file)
    });
    let out = result?;
    // The files committed are in the index as committed; the rest of a file committed in part
    // stays a change of the working copy.
    let mut all: Vec<String> = add.iter().chain(gone).cloned().collect();
    all.extend(partial.iter().map(|f| f.path.clone()));
    git.run_paths(&["reset", "-q"], &all)?;
    Ok(out)
}

impl GitPlugin {
    /// True when some hunks of `path` are left out of the commit.
    pub(super) fn partial(&self, path: &str) -> bool {
        self.hunks.excluded.get(path).is_some_and(|e| !e.is_empty())
    }

    /// The files checked for the commit with some of their hunks left out.
    pub(super) fn partial_files(&self) -> Vec<PartialFile> {
        self.checked()
            .into_iter()
            .filter(|c| hunked(c) && self.partial(&c.path))
            .map(|c| PartialFile {
                excluded: self.hunks.excluded[&c.path].clone(),
                base: (base_of(&c) != c.path).then(|| base_of(&c).to_string()),
                path: c.path,
            })
            .collect()
    }

    /// Takes the hunks clicked in the diff tabs, and tells them what is checked now.
    pub(super) fn sync_checks(&mut self) {
        if !self.checks.shared() {
            return;
        }
        for Toggle {
            path,
            key,
            on,
            keys,
        } in self.checks.take_toggled()
        {
            let change = self.snap.changes.iter().find(|c| c.path == path).cloned();
            if let Some(change) = change.filter(hunked) {
                self.set_hunk_keys(&change, &keys, key, on);
            }
        }
        let files = self
            .snap
            .changes
            .iter()
            .filter(|c| hunked(c))
            .map(|c| {
                let excluded = self.hunks.excluded.get(&c.path).cloned();
                (
                    c.path.clone(),
                    (self.included(c), excluded.unwrap_or_default()),
                )
            })
            .collect();
        self.checks.publish(files);
    }

    /// Reads the hunks of the file selected when it changed, and takes them when read.
    fn hunks_frame(&mut self) {
        if let Some((_, job)) = &self.hunks.job
            && job.is_finished()
            && let Some((path, job)) = self.hunks.job.take()
            && let Ok(hunks) = job.join()
        {
            // Left out hunks that are no more: nothing to leave out of them.
            if let Some(excluded) = self.hunks.excluded.get_mut(&path) {
                excluded.retain(|key| hunks.iter().any(|h| &h.key() == key));
            }
            self.hunks.view = Some((path, hunks));
        }
        let selected = self.selected_change().filter(hunked);
        let Some(change) = selected else {
            self.hunks.view = None;
            return;
        };
        let shown = self.hunks.view.as_ref().map(|(p, _)| p);
        let reading = self.hunks.job.as_ref().map(|(p, _)| p);
        let outdated = shown != Some(&change.path) || self.hunks.stale;
        if outdated
            && reading != Some(&change.path)
            && let Some(repo) = self.repo.clone()
        {
            self.hunks.stale = false;
            let path = change.path.clone();
            let base = base_of(&change).to_string();
            self.hunks.job = Some((
                path.clone(),
                thread::spawn(move || read_hunks_from(&repo, &base, &path)),
            ));
        }
    }

    /// Checks or unchecks a hunk of `path`; the file goes out of the commit with its last hunk.
    fn set_hunk(&mut self, change: &Change, hunks: &[Hunk], key: String, on: bool) {
        let keys: Vec<String> = hunks.iter().map(Hunk::key).collect();
        self.set_hunk_keys(change, &keys, key, on);
    }

    /// Checks or unchecks the hunk `key` of a file whose hunks are `keys`.
    fn set_hunk_keys(&mut self, change: &Change, keys: &[String], key: String, on: bool) {
        if on && !self.included(change) {
            // A file left out: only this hunk goes in.
            self.set_included(change, true);
            let others = keys.iter().filter(|k| **k != key).cloned().collect();
            self.hunks.excluded.insert(change.path.clone(), others);
            return;
        }
        let excluded = self.hunks.excluded.entry(change.path.clone()).or_default();
        if on {
            excluded.remove(&key);
        } else {
            excluded.insert(key);
        }
        if keys.iter().all(|k| excluded.contains(k)) {
            self.set_included(change, false);
        }
    }

    /// The hunks of the file selected, each with its checkbox, under the list of the changes.
    pub(super) fn hunks_panel(&mut self, ui: &mut Ui) {
        self.hunks_frame();
        let Some(change) = self.selected_change() else {
            return;
        };
        let Some((path, hunks)) = self.hunks.view.clone() else {
            return;
        };
        if path != change.path || hunks.is_empty() {
            return;
        }
        let t = self.theme;
        egui::Panel::bottom("git_hunks")
            .resizable(true)
            .default_size(220.0)
            .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(6, 4)))
            .show_separator_line(true)
            .show(ui, |ui| {
                let name = path.rsplit('/').next().unwrap_or(&path);
                ui.label(
                    RichText::new(trf!("git.hunks_of", file = name, count = hunks.len()))
                        .color(t.text_secondary),
                );
                ui.add_space(2.0);
                let font = FontId::monospace(12.0);
                let mut toggled = None;
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for hunk in &hunks {
                            let key = hunk.key();
                            let on = self.included(&change)
                                && !self
                                    .hunks
                                    .excluded
                                    .get(&path)
                                    .is_some_and(|e| e.contains(&key));
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 22.0),
                                egui::Sense::hover(),
                            );
                            let check = super::views::row_check(
                                ui,
                                Id::unique(("git_hunk", &path, &key)),
                                rect.left() + 2.0,
                                rect,
                                Some(on),
                            );
                            if check.clicked() {
                                toggled = Some((key.clone(), !on));
                            }
                            kit::paint_text(
                                ui,
                                rect,
                                rect.left() + 26.0,
                                &hunk_title(hunk),
                                t.text,
                                FontId::proportional(12.5),
                            );
                            hunk_lines(ui, hunk, font.clone(), &t);
                            ui.add_space(4.0);
                        }
                    });
                if let Some((key, on)) = toggled {
                    self.set_hunk(&change, &hunks, key, on);
                }
            });
    }
}

/// What a hunk changes, in words: the lines of the working copy it is on.
fn hunk_title(hunk: &Hunk) -> String {
    let (old, new) = (hunk.old.len(), hunk.new.len());
    let at = |range: &std::ops::Range<usize>| {
        if range.len() <= 1 {
            format!("{}", range.start + 1)
        } else {
            format!("{}–{}", range.start + 1, range.end)
        }
    };
    if new == 0 {
        trf!("git.hunk_deleted", count = old, line = hunk.new.start + 1)
    } else if old == 0 {
        trf!("git.hunk_added", count = new, lines = at(&hunk.new))
    } else {
        trf!("git.hunk_modified", lines = at(&hunk.new))
    }
}

/// The old lines in red and the new ones in green, a long hunk cut.
fn hunk_lines(ui: &mut Ui, hunk: &Hunk, font: FontId, t: &Theme) {
    let lines: Vec<(bool, &str)> = hunk
        .before
        .lines()
        .map(|l| (false, l))
        .chain(hunk.after.lines().map(|l| (true, l)))
        .collect();
    for &(added, line) in lines.iter().take(SHOWN_LINES) {
        let (sign, fill) = if added {
            ("+", t.diff_inserted)
        } else {
            ("-", t.diff_deleted)
        };
        let (rect, _) =
            ui.allocate_exact_size(egui::vec2(ui.available_width(), 16.0), egui::Sense::hover());
        ui.painter().rect_filled(rect, 0.0, fill);
        let shown: String = line.replace('\t', "    ").chars().take(300).collect();
        ui.painter().text(
            pos2(rect.left() + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            format!("{sign} {shown}"),
            font.clone(),
            t.text,
        );
    }
    if lines.len() > SHOWN_LINES {
        ui.label(
            RichText::new(format!("… (+{})", lines.len() - SHOWN_LINES))
                .small()
                .color(t.text_secondary),
        );
    }
}

#[cfg(test)]
#[path = "../../../../../test/plugins/builtins/git/plugin/hunks/tests.rs"]
mod tests;
