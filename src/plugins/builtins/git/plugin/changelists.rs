//! Changelists, as IntelliJ's: the changes of the Commit tool window are grouped in named lists,
//! a new change going to the active one. A file moves to another list by drag and drop or with
//! Move to Another Changelist (F6). Only the files of the active list are checked for the commit
//! at first. The lists are kept in the project, in `.atelier/changelists.json`, out of version
//! control.

use super::views::{
    ChangeAction, field, item, labeled, menu_item, menu_separator, paint_change, plural,
};
use super::*;
use crate::ui as kit;
use egui::{Id, Rect, Sense, Ui, Vec2, pos2};
use serde::{Deserialize, Serialize};

/// The file of the lists, in the `.atelier` folder of the project.
const FILE: &str = "changelists.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ChangeList {
    pub(super) name: String,
    /// The files of the list, by their path in the repository.
    #[serde(default)]
    pub(super) files: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct ChangeLists {
    pub(super) lists: Vec<ChangeList>,
    /// The name of the list new changes go to.
    pub(super) active: String,
    /// Files expected to change soon (unshelved), and the list each one goes to.
    #[serde(skip)]
    incoming: HashMap<String, String>,
}

impl Default for ChangeLists {
    fn default() -> Self {
        let name = tr!("git.changes").to_string();
        Self {
            lists: vec![ChangeList {
                name: name.clone(),
                files: BTreeSet::new(),
            }],
            active: name,
            incoming: HashMap::new(),
        }
    }
}

/// Files dragged from a changelist to another.
#[derive(Clone, Debug)]
pub(super) struct DraggedFiles(pub(super) Vec<String>);

/// What the menu of a changelist asks for.
#[derive(Clone, Debug)]
pub(super) enum ListCommand {
    New,
    Rename(String),
    Activate(String),
    Delete(String),
}

/// The dialogs of the changelists and of the shelf.
pub(super) enum ListDialog {
    /// A new list (`old` None) or a list renamed.
    Edit {
        old: Option<String>,
        name: String,
        active: bool,
    },
    /// Files moved to a list chosen, or to a new one (`target` empty).
    Move {
        paths: Vec<String>,
        target: String,
        name: String,
    },
    /// Changes shelved under a name.
    Shelve { changes: Vec<Change>, name: String },
}

impl ChangeLists {
    /// The lists of the project, the default one when it has none yet.
    pub(super) fn load(root: &Path) -> Self {
        let read = std::fs::read(crate::atelier::dir(root).join(FILE))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok());
        let mut lists = read.unwrap_or_default();
        lists.repair();
        lists
    }

    /// Makes a file read from disk sound: a list at least, names unique, an active list that
    /// exists, a file in one list only.
    fn repair(&mut self) {
        let mut names = HashSet::new();
        self.lists
            .retain(|l| !l.name.trim().is_empty() && names.insert(l.name.clone()));
        if self.lists.is_empty() {
            *self = Self::default();
        }
        if !self.lists.iter().any(|l| l.name == self.active) {
            self.active = self.lists[0].name.clone();
        }
        let mut seen = HashSet::new();
        for list in &mut self.lists {
            list.files.retain(|f| seen.insert(f.clone()));
        }
    }

    pub(super) fn save(&self, root: &Path) {
        crate::atelier::ensure_ignored(root, FILE);
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(crate::atelier::dir(root).join(FILE), json);
        }
    }

    /// The list of a file; the active one for a change not seen yet.
    pub(super) fn list_of(&self, path: &str) -> &str {
        self.lists
            .iter()
            .find(|l| l.files.contains(path))
            .map_or(&self.active, |l| &l.name)
    }

    pub(super) fn exists(&self, name: &str) -> bool {
        self.lists.iter().any(|l| l.name == name)
    }

    fn list_mut(&mut self, name: &str) -> Option<&mut ChangeList> {
        self.lists.iter_mut().find(|l| l.name == name)
    }

    /// Follows the files changed now: a file no longer changed leaves its list, a new one goes
    /// to the list it is expected in, or to the active one. True when a list changed.
    pub(super) fn sync(&mut self, changed: &BTreeSet<String>) -> bool {
        let before = self.lists.clone();
        for list in &mut self.lists {
            list.files.retain(|f| changed.contains(f));
        }
        for path in changed {
            if self.lists.iter().any(|l| l.files.contains(path)) {
                continue;
            }
            let target = self
                .incoming
                .remove(path)
                .filter(|name| self.exists(name))
                .unwrap_or_else(|| self.active.clone());
            if let Some(list) = self.list_mut(&target) {
                list.files.insert(path.clone());
            }
        }
        self.lists != before
    }

    /// The files go to the list `name` when they show up as changed.
    pub(super) fn expect(&mut self, paths: &[String], name: &str) {
        for path in paths {
            self.incoming.insert(path.clone(), name.to_string());
        }
    }

    /// A name for a list: not empty, and not the one of another list.
    fn check_name(&self, name: &str, old: Option<&str>) -> Result<String, String> {
        let name = name.trim();
        if name.is_empty() {
            return Err(tr!("git.changelist_name_empty").into());
        }
        if Some(name) != old && self.exists(name) {
            return Err(trf!("git.changelist_exists", name = name));
        }
        Ok(name.to_string())
    }

    pub(super) fn create(&mut self, name: &str) -> Result<String, String> {
        let name = self.check_name(name, None)?;
        self.lists.push(ChangeList {
            name: name.clone(),
            files: BTreeSet::new(),
        });
        Ok(name)
    }

    pub(super) fn rename(&mut self, old: &str, name: &str) -> Result<String, String> {
        let name = self.check_name(name, Some(old))?;
        if let Some(list) = self.list_mut(old) {
            list.name = name.clone();
        }
        if self.active == old {
            self.active = name.clone();
        }
        for target in self.incoming.values_mut() {
            if target == old {
                *target = name.clone();
            }
        }
        Ok(name)
    }

    /// Deletes a list that is not the active one; its files go to the active list. The files
    /// moved.
    pub(super) fn remove(&mut self, name: &str) -> Vec<String> {
        if name == self.active {
            return Vec::new();
        }
        let Some(at) = self.lists.iter().position(|l| l.name == name) else {
            return Vec::new();
        };
        let files = self.lists.remove(at).files;
        let active = self.active.clone();
        if let Some(list) = self.list_mut(&active) {
            list.files.extend(files.iter().cloned());
        }
        files.into_iter().collect()
    }

    pub(super) fn set_active(&mut self, name: &str) {
        if self.exists(name) {
            self.active = name.to_string();
        }
    }

    /// Moves files to the list `to`, which exists.
    pub(super) fn move_files(&mut self, paths: &[String], to: &str) {
        if !self.exists(to) {
            return;
        }
        for list in &mut self.lists {
            for path in paths {
                list.files.remove(path);
            }
        }
        if let Some(list) = self.list_mut(to) {
            list.files.extend(paths.iter().cloned());
        }
    }
}

/// True for a change that belongs to a changelist: a file under Git, without conflict.
pub(super) fn listed(change: &Change) -> bool {
    !matches!(change.kind, Kind::Untracked | Kind::Conflicted)
}

impl GitPlugin {
    pub(super) fn save_lists(&self) {
        if let Some(project) = &self.project {
            self.changelists.save(project);
        }
    }

    /// Puts the changes of a new status in their lists. A change seen for the first time is
    /// checked for the commit only when it is in the active list.
    pub(super) fn sync_lists(&mut self, changes: &[Change], before: &HashSet<String>) {
        let changed: BTreeSet<String> = changes
            .iter()
            .filter(|c| c.kind != Kind::Untracked)
            .map(|c| c.path.clone())
            .collect();
        if self.changelists.sync(&changed) {
            self.save_lists();
        }
        for change in changes.iter().filter(|c| listed(c)) {
            if !before.contains(&change.path)
                && self.changelists.list_of(&change.path) != self.changelists.active
            {
                self.excluded.insert(change.path.clone());
            }
        }
    }

    /// Moves files to a list; they are checked for the commit when it is the active one.
    pub(super) fn move_to_list(&mut self, paths: Vec<String>, to: &str) {
        self.changelists.move_files(&paths, to);
        let active = self.changelists.active == to;
        for path in &paths {
            if let Some(change) = self.snap.changes.iter().find(|c| &c.path == path).cloned()
                && self.included(&change) != active
            {
                self.set_included(&change, active);
            }
        }
        self.save_lists();
    }

    /// Makes a list the active one: its files are checked for the commit, the others not.
    fn activate_list(&mut self, name: &str) {
        self.changelists.set_active(name);
        let changes: Vec<Change> = self
            .snap
            .changes
            .iter()
            .filter(|c| listed(c))
            .cloned()
            .collect();
        for change in changes {
            let want = self.changelists.list_of(&change.path) == name;
            if self.included(&change) != want {
                self.set_included(&change, want);
            }
        }
        self.save_lists();
    }

    /// The files of the changes with a list, for the Shelve dialog.
    pub(super) fn open_shelve(&mut self, changes: Vec<Change>, name: String) {
        let changes: Vec<Change> = changes.into_iter().filter(listed).collect();
        if changes.is_empty() {
            self.toast(tr!("git.nothing_to_shelve"), true);
            return;
        }
        // Named after the list of the changes, as IntelliJ does.
        let name = if name.is_empty() {
            self.changelists.list_of(&changes[0].path).to_string()
        } else {
            name
        };
        self.list_dialog = Some(ListDialog::Shelve { changes, name });
    }

    /// Opens Move to Another Changelist for files.
    pub(super) fn open_move(&mut self, paths: Vec<String>) {
        if paths.is_empty() {
            return;
        }
        let current = self.changelists.list_of(&paths[0]).to_string();
        let target = self
            .changelists
            .lists
            .iter()
            .map(|l| l.name.clone())
            .find(|n| *n != current)
            .unwrap_or_default();
        self.list_dialog = Some(ListDialog::Move {
            paths,
            target,
            name: String::new(),
        });
    }

    /// F6 in the Commit tool window: the file selected goes to another list.
    pub(super) fn move_selected(&mut self) {
        if let Some(change) = self.selected_change().filter(listed) {
            self.open_move(vec![change.path]);
        }
    }

    pub(super) fn list_command(&mut self, command: ListCommand) {
        match command {
            ListCommand::New => {
                self.list_dialog = Some(ListDialog::Edit {
                    old: None,
                    name: String::new(),
                    active: false,
                })
            }
            ListCommand::Rename(name) => {
                self.list_dialog = Some(ListDialog::Edit {
                    old: Some(name.clone()),
                    name,
                    active: false,
                })
            }
            ListCommand::Activate(name) => self.activate_list(&name),
            ListCommand::Delete(name) => {
                let moved = self.changelists.remove(&name);
                // In the active list now: checked for the commit, as its other files.
                for path in moved {
                    if let Some(change) = self.snap.changes.iter().find(|c| c.path == path).cloned()
                        && !self.included(&change)
                    {
                        self.set_included(&change, true);
                    }
                }
                self.collapsed.remove(&list_key(&name));
                self.save_lists();
            }
        }
    }

    /// The groups of the changelists in the tree of the changes: a row for each list, with its
    /// checkbox, then its files. A list takes the files dropped on it.
    pub(super) fn list_groups(
        &mut self,
        ui: &mut Ui,
        changes: &[Change],
        action: &mut Option<ChangeAction>,
    ) {
        let t = self.theme;
        let lists = self.changelists.lists.clone();
        let several = lists.len() > 1;
        for list in &lists {
            let members: Vec<&Change> = changes
                .iter()
                .filter(|c| listed(c) && self.changelists.list_of(&c.path) == list.name)
                .collect();
            if members.is_empty() && !several {
                continue;
            }
            let key = list_key(&list.name);
            let open = !self.collapsed.contains(&key);
            let included = members.iter().filter(|c| self.included(c)).count();
            let state = match included {
                0 => Some(false),
                n if n == members.len() => Some(true),
                _ => None,
            };
            let (rect, response) = super::views::tree_row(ui, false);
            let left = rect.left() + 4.0;
            kit::paint_chevron(ui, pos2(left + 10.0, rect.center().y), open);
            let active = list.name == self.changelists.active;
            let end = kit::paint_text(
                ui,
                rect,
                left + 46.0,
                &list.name,
                t.text,
                super::views::body(),
            );
            let end = kit::paint_text(
                ui,
                rect,
                end + 8.0,
                &plural(members.len(), tr!("git.file"), tr!("git.files")),
                t.text_secondary,
                super::views::body(),
            );
            if active && several {
                kit::paint_text(
                    ui,
                    rect,
                    end + 8.0,
                    tr!("git.active_changelist"),
                    t.accent,
                    super::views::body(),
                );
            }
            let check = super::views::row_check(
                ui,
                Id::unique(("git_list", &list.name)),
                left + 22.0,
                rect,
                state,
            );
            if check.clicked() {
                for change in &members {
                    self.set_included(change, state != Some(true));
                }
            } else if response.clicked() {
                self.toggle_collapsed(key);
            }
            drop_target(ui, &response, rect, &list.name, action);
            response.context_menu(|ui| {
                ui.set_min_width(240.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                if item(ui, Some("add"), tr!("git.new_changelist")) {
                    *action = Some(ChangeAction::List(ListCommand::New));
                }
                if item(ui, Some("edit"), tr!("git.edit_changelist")) {
                    *action = Some(ChangeAction::List(ListCommand::Rename(list.name.clone())));
                }
                ui.add_enabled_ui(!active, |ui| {
                    if item(ui, None, tr!("git.set_active_changelist")) {
                        *action =
                            Some(ChangeAction::List(ListCommand::Activate(list.name.clone())));
                    }
                    if item(ui, Some("delete"), tr!("git.delete_changelist")) {
                        *action = Some(ChangeAction::List(ListCommand::Delete(list.name.clone())));
                    }
                });
                menu_separator(ui);
                ui.add_enabled_ui(!members.is_empty(), |ui| {
                    if item(ui, Some("shelve"), tr!("git.shelve_changes")) {
                        let changes = members.iter().map(|c| (*c).clone()).collect();
                        *action = Some(ChangeAction::Shelve(changes, list.name.clone()));
                    }
                });
            });
            if !open {
                continue;
            }
            for change in members {
                self.change_row(ui, change, action, Some(&list.name));
            }
        }
    }

    /// The dialogs of the changelists and of the shelf.
    pub(super) fn list_dialog_window(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(mut dialog) = self.list_dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = (false, false);
        let lists: Vec<String> = self
            .changelists
            .lists
            .iter()
            .map(|l| l.name.clone())
            .collect();
        let modal = egui::Modal::new(Id::unique("git_list_dialog"))
            .frame(crate::ui::dialog_frame(ctx))
            .show(ctx, |ui| {
                ui.set_width(420.0);
                ui.spacing_mut().item_spacing.y = 8.0;
                match &mut dialog {
                    ListDialog::Edit { old, name, active } => {
                        let title = if old.is_some() {
                            tr!("git.edit_changelist")
                        } else {
                            tr!("git.new_changelist_title")
                        };
                        kit::dialog_title(ui, title);
                        labeled(ui, tr!("git.name"), |ui| field(ui, name, "")).request_focus();
                        if old.is_none() {
                            kit::checkbox(ui, active, tr!("git.set_active_changelist"));
                        }
                        let button = if old.is_some() {
                            tr!("git.rename")
                        } else {
                            tr!("git.create")
                        };
                        (ok, cancel) = kit::dialog_buttons(ui, button);
                    }
                    ListDialog::Move {
                        paths,
                        target,
                        name,
                    } => {
                        kit::dialog_title(ui, tr!("git.move_files_to_changelist"));
                        super::views::secondary(
                            ui,
                            plural(paths.len(), tr!("git.file"), tr!("git.files")),
                        );
                        for list in &lists {
                            kit::radio_value(ui, target, list.clone(), list);
                        }
                        let mut new = target.is_empty();
                        if kit::radio(ui, new, tr!("git.new_changelist_option")).clicked() {
                            target.clear();
                            new = true;
                        }
                        if new {
                            labeled(ui, tr!("git.name"), |ui| field(ui, name, "")).request_focus();
                        }
                        (ok, cancel) = kit::dialog_buttons(ui, tr!("git.move"));
                    }
                    ListDialog::Shelve { changes, name } => {
                        kit::dialog_title(ui, tr!("git.shelve_changes_title"));
                        labeled(ui, tr!("git.message"), |ui| field(ui, name, "")).request_focus();
                        let t = self.theme;
                        egui::ScrollArea::vertical()
                            .max_height(200.0)
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for change in changes.iter() {
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), kit::ROW),
                                        Sense::hover(),
                                    );
                                    paint_change(ui, rect, rect.left() + 6.0, change, &t);
                                }
                            });
                        (ok, cancel) = kit::dialog_buttons(ui, tr!("git.shelve"));
                    }
                }
            });
        cancel |= modal.should_close();
        if cancel && !ok {
            return;
        }
        if !ok {
            self.list_dialog = Some(dialog);
            return;
        }
        match dialog {
            ListDialog::Edit { old, name, active } => {
                let done = match &old {
                    Some(old) => self.changelists.rename(old, &name),
                    None => self.changelists.create(&name),
                };
                match done {
                    Ok(name) => {
                        if let Some(old) = old {
                            if self.collapsed.remove(&list_key(&old)) {
                                self.collapsed.insert(list_key(&name));
                            }
                            self.save_lists();
                        } else if active {
                            self.activate_list(&name);
                        } else {
                            self.save_lists();
                        }
                    }
                    Err(e) => {
                        self.toast(e, true);
                        self.list_dialog = Some(ListDialog::Edit { old, name, active });
                    }
                }
            }
            ListDialog::Move {
                paths,
                target,
                name,
            } => {
                if !target.is_empty() {
                    self.move_to_list(paths, &target);
                    return;
                }
                match self.changelists.create(&name) {
                    Ok(created) => self.move_to_list(paths, &created),
                    Err(e) => {
                        self.toast(e, true);
                        self.list_dialog = Some(ListDialog::Move {
                            paths,
                            target,
                            name,
                        });
                    }
                }
            }
            ListDialog::Shelve { changes, name } => self.shelve(changes, name, host),
        }
    }
}

/// The key of a list among the collapsed nodes of the tree.
pub(super) fn list_key(name: &str) -> String {
    format!("changes:list:{name}")
}

/// A row that takes files dropped on it into the list `name`, outlined while they hover it.
pub(super) fn drop_target(
    ui: &Ui,
    response: &egui::Response,
    rect: Rect,
    name: &str,
    action: &mut Option<ChangeAction>,
) {
    let t = kit::theme(ui.ctx());
    if response.dnd_hover_payload::<DraggedFiles>().is_some() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            t.components.row.radius,
            egui::Stroke::new(1.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    if let Some(files) = response.dnd_release_payload::<DraggedFiles>() {
        *action = Some(ChangeAction::MoveTo(files.0.clone(), name.to_string()));
    }
}

/// The item Move to Another Changelist of the menu of a file, with its shortcut.
pub(super) fn move_item(ui: &mut Ui) -> bool {
    let keys = crate::keymap::shortcut("git.move_to_changelist");
    let clicked = menu_item(ui, None, tr!("git.move_to_another_changelist"), &keys).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

#[cfg(test)]
#[path = "../../../../../test/plugins/builtins/git/plugin/changelists/tests.rs"]
mod tests;
