//! The Local History window, as IntelliJ shows it for a folder or the project: the versions
//! Atelier kept of the files under a folder ([`crate::app::history`]), the latest first, with
//! the labels put on the project among them, a field to filter them by path or label, what the
//! selected version changed (or how it differs from the file now), and buttons to restore it
//! or to bring back a deleted file. Also the Put Label… action, and [`put_label`] for the code
//! that changes many files at once (a Git update).

use crate::{
    app::history::{self, Change, Entry, Kind, Label, Row},
    plugins::builtin::{BuiltinPlugin, Command, Host},
    ui,
};
use eframe::egui::{self, Align2, FontId, RichText, Sense, pos2, vec2};
use std::path::{Path, PathBuf};

/// The id of the plugin, for [`crate::keymap`] and the menus.
pub const ID: &str = "local_history";

const ROW_HEIGHT: f32 = 22.0;

/// Puts the label `name` on the project at `root` now: a mark in its Local History, before
/// something changes many files.
pub fn put_label(root: &Path, name: &str) {
    history::put_label(&crate::cli::data_dir(), root, name);
}

/// When the last label before a refactoring was put, for [`label_before_server_edit`].
static LAST_REFACTORING: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// A label put by a refactoring this long before covers the changes of the server that follow
/// it (a move or a code action of jdtls makes its changes through the server).
const SAME_REFACTORING: std::time::Duration = std::time::Duration::from_secs(10);

/// The label put before a refactoring: "Before Rename".
pub fn before_refactoring(name: &str) -> String {
    trf!(
        "local_history.before_refactoring",
        name = name.trim().trim_end_matches('…')
    )
}

/// Puts the label "Before <refactoring>" on the project, as IntelliJ does before a rename, a
/// change of signature, a move, an extraction or an inlining.
pub fn label_before(root: &Path, refactoring: &str) {
    put_label(root, &before_refactoring(refactoring));
    if let Ok(mut last) = LAST_REFACTORING.lock() {
        *last = Some(std::time::Instant::now());
    }
}

/// Whether the changes a language server asks for need a label of their own: they touch
/// several files, and no refactoring put one just before (`since` it was put).
pub fn server_edit_needs_label(files: usize, since: Option<std::time::Duration>) -> bool {
    files > 1 && since.is_none_or(|since| since > SAME_REFACTORING)
}

/// Before the changes of a language server to `files` files: "Before <its label>", or "Before
/// Refactoring", unless they are one file's or a refactoring just put its label.
pub fn label_before_server_edit(root: &Path, files: usize, label: Option<&str>) {
    let since = LAST_REFACTORING
        .lock()
        .ok()
        .and_then(|last| last.map(|at| at.elapsed()));
    if server_edit_needs_label(files, since) {
        label_before(root, label.unwrap_or(tr!("local_history.refactoring")));
    }
}

/// How long ago a time in milliseconds was, from `now`.
pub fn ago(now: u64, at: u64) -> String {
    let seconds = now.saturating_sub(at) / 1000;
    match seconds {
        0..60 => tr!("just_now").into(),
        60..3600 => trf!("min_ago", s = seconds / 60),
        3600..86_400 => trf!("h_ago", s = seconds / 3600),
        _ => trf!("days_ago", s = seconds / 86_400),
    }
}

/// The word of the kind of a change.
fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Created => tr!("local_history.created"),
        Kind::Changed => tr!("local_history.changed"),
        Kind::Deleted => tr!("local_history.deleted"),
    }
}

/// The two texts the diff of a change sets against each other: the version before it and the
/// version, or the version and the file now (nothing for a file that is gone).
pub fn sides(change: &Change, against_current: bool) -> (String, String) {
    let read = |path: &Path| std::fs::read_to_string(path).unwrap_or_default();
    let version = read(&change.version.path);
    if against_current {
        (version, read(&change.file))
    } else {
        (
            change.previous.as_deref().map(read).unwrap_or_default(),
            version,
        )
    }
}

/// The history window of a folder, of the project or of a file.
struct View {
    root: PathBuf,
    /// The folder or file whose history is shown.
    scope: PathBuf,
    changes: Vec<Change>,
    labels: Vec<Label>,
    filter: String,
    /// The rows for `filter`, and the filter they are for.
    shown: Option<(String, Vec<Entry>)>,
    /// The version selected.
    selected: Option<PathBuf>,
    against_current: bool,
    /// The diff of the selection: for which version and side, and its rows.
    diff: Option<((PathBuf, bool), Vec<Row>)>,
    focused: bool,
}

impl View {
    fn new(root: PathBuf, scope: PathBuf) -> Self {
        let mut view = View {
            root,
            scope,
            changes: Vec::new(),
            labels: Vec::new(),
            filter: String::new(),
            shown: None,
            selected: None,
            against_current: false,
            diff: None,
            focused: false,
        };
        view.load();
        view
    }

    fn load(&mut self) {
        let base = crate::cli::data_dir();
        self.changes = history::changes_under(&base, &self.root, &self.scope);
        self.labels = history::labels(&base, &self.root);
        self.shown = None;
        self.diff = None;
        if (self.selected.as_ref())
            .is_some_and(|s| !self.changes.iter().any(|c| &c.version.path == s))
        {
            self.selected = None;
        }
    }

    fn entries(&mut self) -> &[Entry] {
        if self.shown.as_ref().is_none_or(|(f, _)| *f != self.filter) {
            let entries = history::timeline(&self.changes, &self.labels, &self.root, &self.filter);
            self.shown = Some((self.filter.clone(), entries));
        }
        &self.shown.as_ref().expect("just set").1
    }

    fn selected_change(&self) -> Option<&Change> {
        let selected = self.selected.as_ref()?;
        self.changes.iter().find(|c| &c.version.path == selected)
    }

    fn rows(&mut self) -> &[Row] {
        let key = self.selected.clone().map(|v| (v, self.against_current));
        let stale = self.diff.as_ref().map(|(k, _)| Some(k)) != Some(key.as_ref());
        if stale {
            self.diff = key.and_then(|key| {
                let change = self.selected_change()?;
                let (old, new) = sides(change, self.against_current);
                Some((key, history::compare(&old, &new)))
            });
        }
        self.diff.as_ref().map_or(&[], |(_, rows)| rows.as_slice())
    }

    fn title(&self) -> String {
        if self.scope == self.root {
            tr!("local_history.project_history").into()
        } else {
            trf!(
                "local_history.history_of",
                path = history::relative(&self.root, &self.scope)
            )
        }
    }
}

/// What a click in the window asks for.
enum Action {
    Restore(Change),
    ShowDiff(Change),
    Open(PathBuf),
}

#[derive(Default)]
pub struct LocalHistoryPlugin {
    view: Option<View>,
    /// The name being typed in Put Label…, while it is asked.
    label: Option<String>,
}

impl LocalHistoryPlugin {
    fn open(&mut self, root: &Path, scope: PathBuf) {
        self.view = Some(View::new(root.to_path_buf(), scope));
    }

    fn label_window(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(name) = &mut self.label else {
            return;
        };
        let modal = ui::modal(ctx, "local_history_label").show(ctx, |ui| {
            ui.set_width(380.0);
            ui::dialog_title(ui, tr!("local_history.put_label_title"));
            let field = ui.add(
                egui::TextEdit::singleline(name)
                    .id_salt("local_history_label_name")
                    .hint_text(tr!("local_history.label_name"))
                    .desired_width(f32::INFINITY),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            ui::dialog_buttons(ui, tr!("local_history.put_label"))
        });
        let (ok, cancel) = modal.inner;
        if ok && !name.trim().is_empty() {
            put_label(host.root(), name);
            host.notify(trf!("local_history.label_put", name = name.trim()));
            self.label = None;
            if let Some(view) = &mut self.view {
                view.load();
            }
        } else if cancel || modal.should_close() {
            self.label = None;
        }
    }

    fn history_window(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(view) = &mut self.view else {
            return;
        };
        let t = ui::theme(ctx);
        let mut open = true;
        let mut action = None;
        let mut refresh = false;
        let now = history::now_ms();
        let title = view.title();
        egui::Window::new(&title)
            .id(egui::Id::unique("local_history_window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .default_size([960.0, 560.0])
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let field =
                        ui::search_field(ui, &mut view.filter, tr!("local_history.filter"), 300.0);
                    if !std::mem::replace(&mut view.focused, true) {
                        field.request_focus();
                    }
                    refresh |=
                        ui::icon_button(ui, "refresh", tr!("local_history.refresh")).clicked();
                    ui.add_space(8.0);
                    ui::checkbox(
                        ui,
                        &mut view.against_current,
                        tr!("local_history.against_current"),
                    );
                });
                ui.add_space(4.0);
                let height = ui.available_height().max(200.0);
                ui.horizontal_top(|ui| {
                    ui.allocate_ui(vec2(360.0, height), |ui| {
                        let root = view.root.clone();
                        let selected = view.selected.clone();
                        let mut pick = None;
                        let entries = view.entries();
                        egui::ScrollArea::vertical()
                            .id_salt("local_history_list")
                            .auto_shrink([false, false])
                            .max_height(height)
                            .show_rows(ui, ROW_HEIGHT, entries.len(), |ui, range| {
                                ui.spacing_mut().item_spacing.y = 0.0;
                                for entry in &entries[range] {
                                    match entry {
                                        Entry::Label(label) => {
                                            let (rect, _) = ui.allocate_exact_size(
                                                vec2(ui.available_width(), ROW_HEIGHT),
                                                Sense::hover(),
                                            );
                                            let painter = ui.painter_at(rect);
                                            let y = rect.center().y;
                                            painter.hline(
                                                rect.x_range(),
                                                y,
                                                (1.0, t.text_secondary.gamma_multiply(0.4)),
                                            );
                                            let text = format!(
                                                " {}  ·  {} ",
                                                label.name,
                                                ago(now, label.at)
                                            );
                                            let galley = ui::elided(
                                                ui,
                                                &text,
                                                FontId::proportional(12.0),
                                                t.text_secondary,
                                                rect.width() - 24.0,
                                            );
                                            let at =
                                                pos2(rect.left() + 12.0, y - galley.size().y / 2.0);
                                            painter.rect_filled(
                                                egui::Rect::from_min_size(at, galley.size()),
                                                0.0,
                                                ui.visuals().window_fill,
                                            );
                                            painter.galley(at, galley, t.text_secondary);
                                        }
                                        Entry::Change(change) => {
                                            let on =
                                                selected.as_ref() == Some(&change.version.path);
                                            let (rect, response) = ui::row(ui, on);
                                            let when = ago(now, change.version.at);
                                            let kind = kind_label(change.kind);
                                            let path = history::relative(&root, &change.file);
                                            let text = format!("{when}  ·  {path}");
                                            let font = FontId::proportional(12.5);
                                            let kind_width = 70.0;
                                            let galley = ui::elided(
                                                ui,
                                                &text,
                                                font.clone(),
                                                t.text,
                                                rect.width() - kind_width - 16.0,
                                            );
                                            let y = rect.center().y;
                                            ui.painter().galley(
                                                pos2(rect.left() + 8.0, y - galley.size().y / 2.0),
                                                galley,
                                                t.text,
                                            );
                                            let color = match change.kind {
                                                Kind::Deleted => t.deleted,
                                                Kind::Created => t.added,
                                                Kind::Changed => t.text_secondary,
                                            };
                                            ui.painter().text(
                                                pos2(rect.right() - 8.0, y),
                                                Align2::RIGHT_CENTER,
                                                kind,
                                                font,
                                                color,
                                            );
                                            let response = response
                                                .on_hover_text(change.file.display().to_string());
                                            if response.clicked() {
                                                pick = Some(change.version.path.clone());
                                            }
                                            if response.double_clicked() {
                                                action = Some(Action::ShowDiff(change.clone()));
                                            }
                                        }
                                    }
                                }
                                if entries.is_empty() {
                                    ui.label(
                                        RichText::new(tr!("local_history.empty"))
                                            .color(t.text_secondary),
                                    );
                                }
                            });
                        if pick.is_some() {
                            view.selected = pick;
                        }
                    });
                    ui.separator();
                    ui.vertical(|ui| {
                        let Some(change) = view.selected_change().cloned() else {
                            ui.label(
                                RichText::new(tr!("local_history.select_version"))
                                    .color(t.text_secondary),
                            );
                            return;
                        };
                        ui.horizontal(|ui| {
                            let path = history::relative(&view.root, &change.file);
                            ui.label(RichText::new(path).strong());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let gone = !change.file.exists();
                                    let restore = if gone {
                                        tr!("local_history.restore_file")
                                    } else {
                                        tr!("local_history.revert")
                                    };
                                    if ui::primary_button(ui, restore).clicked() {
                                        action = Some(Action::Restore(change.clone()));
                                    }
                                    if ui::button(ui, tr!("local_history.show_diff")).clicked() {
                                        action = Some(Action::ShowDiff(change.clone()));
                                    }
                                    if !gone && ui::button(ui, tr!("local_history.open")).clicked()
                                    {
                                        action = Some(Action::Open(change.file.clone()));
                                    }
                                },
                            );
                        });
                        ui.add_space(4.0);
                        let font = FontId::monospace(12.5);
                        let row_height = ui.fonts_mut(|f| f.row_height(&font)) + 2.0;
                        let rows = view.rows();
                        if rows.is_empty() {
                            ui.label(tr!("version_same"));
                        }
                        egui::ScrollArea::both()
                            .id_salt("local_history_diff")
                            .auto_shrink([false, false])
                            .show_rows(ui, row_height, rows.len(), |ui, range| {
                                for row in &rows[range] {
                                    let (number, line, fill) = match row {
                                        Row::Same(n, text) => {
                                            (n.to_string(), format!("  {text}"), None)
                                        }
                                        Row::Added(n, text) => (
                                            n.to_string(),
                                            format!("+ {text}"),
                                            Some(t.diff_inserted),
                                        ),
                                        Row::Removed(n, text) => (
                                            n.to_string(),
                                            format!("- {text}"),
                                            Some(t.diff_deleted),
                                        ),
                                        Row::Skipped(n) => {
                                            (String::new(), trf!("lines_skipped", n = n), None)
                                        }
                                    };
                                    let (rect, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width().max(500.0), row_height),
                                        Sense::hover(),
                                    );
                                    let painter = ui.painter_at(rect);
                                    if let Some(fill) = fill {
                                        painter.rect_filled(rect, 0.0, fill);
                                    }
                                    painter.text(
                                        pos2(rect.left() + 40.0, rect.center().y),
                                        Align2::RIGHT_CENTER,
                                        number,
                                        font.clone(),
                                        t.line_number,
                                    );
                                    painter.text(
                                        pos2(rect.left() + 50.0, rect.center().y),
                                        Align2::LEFT_CENTER,
                                        line,
                                        font.clone(),
                                        t.text,
                                    );
                                }
                            });
                    });
                });
            });
        if refresh {
            view.load();
        }
        match action {
            Some(Action::Restore(change)) => {
                let base = crate::cli::data_dir();
                match history::restore(&base, &view.root, &change.version.path, &change.file) {
                    Ok(()) => {
                        host.reload_files();
                        host.notify(trf!(
                            "local_history.restored",
                            path = history::relative(&view.root, &change.file)
                        ));
                        view.load();
                    }
                    Err(e) => host.notify(format!("{e}")),
                }
            }
            Some(Action::ShowDiff(change)) => {
                let (old, new) = sides(&change, view.against_current);
                let when = ago(now, change.version.at);
                let (left, right) = if view.against_current {
                    (when, tr!("local_history.current").to_string())
                } else {
                    (tr!("local_history.before").to_string(), when)
                };
                host.open_diff(crate::diff_tab::DiffRequest {
                    path: history::relative(&view.root, &change.file),
                    left_title: left,
                    right_title: right,
                    old,
                    new,
                    checks: None,
                });
            }
            Some(Action::Open(path)) => host.open_file(path),
            None => {}
        }
        if !open {
            self.view = None;
        }
    }
}

impl BuiltinPlugin for LocalHistoryPlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        ID
    }
    fn name(&self) -> &'static str {
        tr!("local_history")
    }
    fn description(&self) -> &'static str {
        tr!("local_history.description")
    }
    fn icon(&self) -> &'static str {
        "refresh"
    }

    fn shortcuts(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let pressed = |id| crate::keymap::pressed(ctx, id);
        if pressed("local_history.put_label") {
            self.run_command("put_label", host);
        }
        if pressed("local_history.show_project") {
            self.run_command("project", host);
        }
    }

    fn windows(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.history_window(ctx, host);
        self.label_window(ctx, host);
    }

    fn commands(&self) -> Vec<Command> {
        vec![
            Command {
                id: "project",
                label: tr!("local_history.show_project_history").into(),
            },
            Command {
                id: "file",
                label: tr!("local_history.show_file_history").into(),
            },
            Command {
                id: "put_label",
                label: tr!("local_history.put_label_dots").into(),
            },
        ]
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        let root = host.root().to_path_buf();
        match id {
            "project" => self.open(&root, root.clone()),
            "file" => match host.active_file() {
                Some(file) => self.open(&root, file),
                None => self.open(&root, root.clone()),
            },
            "put_label" => self.label = Some(String::new()),
            _ => {}
        }
    }

    fn tree_commands(&self, paths: &[PathBuf]) -> Vec<Command> {
        match paths {
            [_] => vec![Command {
                id: "show",
                label: tr!("local_history.show_history").into(),
            }],
            _ => Vec::new(),
        }
    }

    fn run_tree_command(&mut self, id: &str, paths: &[PathBuf], host: &mut dyn Host) {
        if let ("show", [path]) = (id, paths) {
            let root = host.root().to_path_buf();
            self.open(&root, path.clone());
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/local_history/mod_tests.rs"]
mod tests;
