//! The shelf, as IntelliJ's: changes put aside as a patch in the project
//! (`.atelier/shelf/<date>/shelved.patch`, out of version control) and taken out of the working
//! copy; Unshelve applies the patch back with `git apply --3way`, which reports the conflicts.
//! The Stash is another thing, kept as it is.

use super::views::{item, paint_change, plural, tool_separator, toolbar, tree_row};
use super::*;
use crate::ui as kit;
use egui::{Rect, Ui, Vec2, pos2};
use serde::{Deserialize, Serialize};

const PATCH: &str = "shelved.patch";
const INFO: &str = "info.json";

/// A file shelved: its path, its old path when it was renamed, and whether HEAD has it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ShelvedFile {
    pub(super) path: String,
    #[serde(default)]
    pub(super) orig: Option<String>,
    /// Not in HEAD: added or renamed.
    #[serde(default)]
    pub(super) new: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Info {
    pub(super) name: String,
    /// When it was shelved, in seconds since 1970.
    pub(super) date: i64,
    pub(super) files: Vec<ShelvedFile>,
}

/// Changes on the shelf: their folder and what they are.
#[derive(Clone, Debug)]
pub(super) struct Shelved {
    pub(super) dir: PathBuf,
    pub(super) info: Info,
}

#[derive(Default)]
pub(super) struct ShelfState {
    pub(super) entries: Vec<Shelved>,
    pub(super) stale: bool,
    pub(super) selected: Option<PathBuf>,
}

/// The shelf of a project.
pub(super) fn shelf_dir(project: &Path) -> PathBuf {
    crate::atelier::dir(project).join("shelf")
}

/// A file as git names it from the root of the repository: relative when it is inside, so the
/// git of a WSL distribution reads it too.
fn git_path(git: &Repo, file: &Path) -> String {
    let file = repo::simplify(file);
    match file.strip_prefix(repo::simplify(&git.root)) {
        Ok(rel) => rel
            .components()
            .map(|c| c.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => file.display().to_string(),
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Shelves `changes` under `name` in `shelf`: their diff from HEAD goes into a patch, then the
/// working copy and the index get these files back as HEAD has them. The folder of the patch.
pub(super) fn shelve(git: &Repo, shelf: &Path, name: &str, changes: &[Change]) -> Result<PathBuf> {
    let changes: Vec<&Change> = changes.iter().filter(|c| changelists::listed(c)).collect();
    if changes.is_empty() {
        bail!(tr!("git.nothing_to_shelve"));
    }
    if git.read(&["rev-parse", "--verify", "-q", "HEAD"]).is_err() {
        bail!(tr!("git.shelve_needs_commit"));
    }
    let date = now();
    let mut dir = shelf.join(date.to_string());
    let mut n = 1;
    while dir.exists() {
        dir = shelf.join(format!("{date}-{n}"));
        n += 1;
    }
    std::fs::create_dir_all(&dir)?;
    let patch = dir.join(PATCH);
    let mut paths: Vec<String> = Vec::new();
    for change in &changes {
        paths.push(change.path.clone());
        paths.extend(change.orig.clone());
    }
    let output = format!("--output={}", git_path(git, &patch));
    let mut args = vec![
        "diff",
        "--binary",
        "--no-color",
        "--no-ext-diff",
        &output,
        "HEAD",
        "--",
    ];
    args.extend(paths.iter().map(String::as_str));
    let written = git
        .run(&args)
        .map(|_| std::fs::metadata(&patch).map_or(0, |m| m.len()));
    if !matches!(written, Ok(size) if size > 0) {
        let _ = std::fs::remove_dir_all(&dir);
        written?;
        bail!(tr!("git.nothing_to_shelve"));
    }
    let files: Vec<ShelvedFile> = changes
        .iter()
        .map(|c| ShelvedFile {
            path: c.path.clone(),
            orig: c.orig.clone(),
            new: matches!(c.kind, Kind::Added | Kind::Renamed),
        })
        .collect();
    let info = Info {
        name: name.trim().to_string(),
        date,
        files,
    };
    std::fs::write(dir.join(INFO), serde_json::to_vec_pretty(&info)?)?;
    // The working copy as HEAD has it, for these files.
    let mut back = Vec::new();
    let mut gone = Vec::new();
    for change in &changes {
        match change.kind {
            Kind::Added => gone.push(change.path.clone()),
            Kind::Renamed => {
                gone.push(change.path.clone());
                back.extend(change.orig.clone());
            }
            _ => back.push(change.path.clone()),
        }
    }
    if !back.is_empty() {
        git.run_paths(
            &["restore", "--source=HEAD", "--staged", "--worktree"],
            &back,
        )?;
    }
    if !gone.is_empty() {
        git.run_paths(&["rm", "--cached", "-f", "-q", "--ignore-unmatch"], &gone)?;
        for path in &gone {
            let _ = std::fs::remove_file(git.abs(path));
        }
    }
    Ok(dir)
}

/// The changes on the shelf, the last shelved first.
pub(super) fn list(shelf: &Path) -> Vec<Shelved> {
    let Ok(entries) = std::fs::read_dir(shelf) else {
        return Vec::new();
    };
    let mut found: Vec<Shelved> = entries
        .flatten()
        .filter(|e| e.path().join(PATCH).is_file())
        .filter_map(|e| {
            let info = std::fs::read(e.path().join(INFO)).ok()?;
            Some(Shelved {
                dir: e.path(),
                info: serde_json::from_slice(&info).ok()?,
            })
        })
        .collect();
    found.sort_by(|a, b| b.info.date.cmp(&a.info.date).then(b.dir.cmp(&a.dir)));
    found
}

/// Applies shelved changes back to the working copy, with a three-way merge where the files
/// changed since: an error names the files left in conflict, and the changes stay on the shelf.
/// Applied, they leave it.
pub(super) fn unshelve(git: &Repo, entry: &Shelved) -> Result<String> {
    let patch = git_path(git, &entry.dir.join(PATCH));
    let out = git.run(&["apply", "--3way", "--whitespace=nowarn", &patch])?;
    // `--3way` stages what it applies: the files HEAD has go back to changes of the working
    // copy; the new ones stay added (and a renamed file renamed).
    let unstaged: Vec<String> = entry
        .info
        .files
        .iter()
        .filter(|f| !f.new)
        .map(|f| f.path.clone())
        .collect();
    if !unstaged.is_empty() {
        git.run_paths(&["reset", "-q"], &unstaged)?;
    }
    std::fs::remove_dir_all(&entry.dir)?;
    Ok(out)
}

impl GitPlugin {
    fn shelf_path(&self) -> Option<PathBuf> {
        self.project.as_deref().map(shelf_dir)
    }

    /// Shelves changes in the background.
    pub(super) fn shelve(&mut self, changes: Vec<Change>, name: String, host: &mut dyn Host) {
        let (Some(shelf), Some(project)) = (self.shelf_path(), self.project.clone()) else {
            return;
        };
        if !host.save_files() {
            return;
        }
        // Out of version control, as IntelliJ's `.idea/shelf`.
        crate::atelier::ensure_ignored(&project, "shelf/");
        self.spawn(tr!("git.shelving"), After::Nothing, move |git| {
            shelve(git, &shelf, &name, &changes).map(|_| String::new())
        });
    }

    fn unshelve(&mut self, entry: Shelved, host: &mut dyn Host) {
        if !host.save_files() {
            return;
        }
        // The files go back to the list they were shelved from, made again if it is gone.
        let name = entry.info.name.clone();
        if !name.is_empty()
            && !self.changelists.exists(&name)
            && self.changelists.create(&name).is_ok()
        {
            self.save_lists();
        }
        if self.changelists.exists(&name) {
            let paths: Vec<String> = entry.info.files.iter().map(|f| f.path.clone()).collect();
            self.changelists.expect(&paths, &name);
        }
        self.spawn(tr!("git.unshelving"), After::Nothing, move |git| {
            unshelve(git, &entry)
        });
    }

    fn delete_shelved(&mut self, entry: Shelved) {
        let label = entry.info.name.clone();
        let date = repo::date(entry.info.date, "+0000");
        let pending = self.pending(tr!("git.delete_shelved"), After::Nothing, move |_| {
            std::fs::remove_dir_all(&entry.dir)?;
            Ok(String::new())
        });
        self.confirm(
            tr!("git.delete_shelved"),
            trf!("git.shelved_will_be_deleted", name = label, date = date),
            Vec::new(),
            pending,
        );
    }

    /// The Shelf tab of the Commit tool window: the changes shelved, the last first, each with
    /// its files.
    pub(super) fn shelf_view(&mut self, ui: &mut Ui, host: &mut dyn Host) {
        let t = self.theme;
        // Read again after an operation: a few small files.
        if self.shelf.stale {
            self.shelf.entries = self.shelf_path().map(|p| list(&p)).unwrap_or_default();
            self.shelf.stale = false;
        }
        let selected = self
            .shelf
            .selected
            .as_ref()
            .and_then(|dir| self.shelf.entries.iter().find(|e| &e.dir == dir))
            .cloned();
        let mut command: Option<(&str, Shelved)> = None;
        toolbar(ui, |ui| {
            if kit::icon_button(ui, "refresh", tr!("git.refresh")).clicked() {
                self.shelf.stale = true;
            }
            tool_separator(ui);
            let enabled = selected.is_some();
            if kit::icon_button_enabled(ui, "unshelve", enabled, tr!("git.unshelve")).clicked()
                && let Some(entry) = &selected
            {
                command = Some(("unshelve", entry.clone()));
            }
            if kit::icon_button_enabled(ui, "delete", enabled, tr!("git.delete_shelved")).clicked()
                && let Some(entry) = &selected
            {
                command = Some(("delete", entry.clone()));
            }
        });
        let mut select = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for entry in &self.shelf.entries {
                    let open = selected.as_ref().is_some_and(|s| s.dir == entry.dir);
                    let (rect, response) = tree_row(ui, open);
                    let left = rect.left() + 4.0;
                    kit::paint_chevron(ui, pos2(left + 10.0, rect.center().y), open);
                    kit::paint_icon(
                        ui,
                        "shelve",
                        Rect::from_min_size(
                            pos2(left + 22.0, rect.center().y - 8.0),
                            Vec2::splat(16.0),
                        ),
                    );
                    let name = if entry.info.name.is_empty() {
                        tr!("git.shelf")
                    } else {
                        &entry.info.name
                    };
                    let body = super::views::body();
                    let end = kit::paint_text(ui, rect, left + 44.0, name, t.text, body.clone());
                    let detail = format!(
                        "{}  ·  {}",
                        repo::date(entry.info.date, "+0000"),
                        plural(entry.info.files.len(), tr!("git.file"), tr!("git.files"))
                    );
                    kit::paint_text(ui, rect, end + 8.0, &detail, t.text_secondary, body);
                    if response.clicked() || response.secondary_clicked() {
                        select = Some(entry.dir.clone());
                    }
                    if response.double_clicked() {
                        command = Some(("unshelve", entry.clone()));
                    }
                    response.context_menu(|ui| {
                        ui.set_min_width(200.0);
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if item(ui, Some("unshelve"), tr!("git.unshelve")) {
                            command = Some(("unshelve", entry.clone()));
                        }
                        if item(ui, Some("delete"), tr!("git.delete_shelved")) {
                            command = Some(("delete", entry.clone()));
                        }
                    });
                    if open {
                        for file in &entry.info.files {
                            let (rect, response) = tree_row(ui, false);
                            let change = Change {
                                path: file.path.clone(),
                                orig: file.orig.clone(),
                                kind: match (&file.orig, file.new) {
                                    (Some(_), true) => Kind::Renamed,
                                    (None, true) => Kind::Added,
                                    _ => Kind::Modified,
                                },
                            };
                            paint_change(ui, rect, rect.left() + 48.0, &change, &t);
                            let _ = response.on_hover_text_at_pointer(&file.path);
                        }
                    }
                }
                if self.shelf.entries.is_empty() {
                    kit::paint_centered(ui, ui.max_rect(), tr!("git.no_shelved_changes"));
                }
            });
        if let Some(dir) = select {
            self.shelf.selected = if self.shelf.selected.as_ref() == Some(&dir) {
                None
            } else {
                Some(dir)
            };
        }
        match command {
            Some(("unshelve", entry)) => self.unshelve(entry, host),
            Some((_, entry)) => self.delete_shelved(entry),
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "../../../../../test/plugins/builtins/git/plugin/shelf/tests.rs"]
mod tests;
