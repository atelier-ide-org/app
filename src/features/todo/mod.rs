//! The TODO tool window: the TODO and FIXME comments of the project, grouped by file, as
//! IntelliJ lists them. The project is read in the background the first time the window shows,
//! again with its refresh button or after the patterns of Settings > Editor > TODO change, and
//! a file again each time it is saved. A filter keeps the TODOs whose text or file has a word.

pub mod patterns;
pub mod scan;

use crate::{
    plugins::builtin::{BuiltinPlugin, Dock, Host, ToolWindow},
    ui,
};
use eframe::egui::{self, Color32, FontId, RichText, TextFormat, text::LayoutJob};
use scan::Todo;
use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

/// Alt+6 is the Problems window's, as in today's IntelliJ, where TODO has no shortcut either.
pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "todo.list",
    title: crate::i18n::Text("todo.todo"),
    icon: "todo",
    dock: Dock::Bottom,
    shortcut: "",
}];

const ROW_HEIGHT: f32 = 22.0;

/// What the scan found so far.
#[derive(Default)]
pub struct Found {
    /// The TODOs of each file; a file saved without any keeps an empty list.
    pub files: BTreeMap<PathBuf, Vec<Todo>>,
    pub done: bool,
}

/// A row of the tree: a file, or one of its TODOs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    File(&'a Path, usize),
    Item(&'a Path, &'a Todo),
}

impl Found {
    /// The TODOs and the files that have some.
    pub fn counts(&self) -> (usize, usize) {
        self.files
            .values()
            .filter(|t| !t.is_empty())
            .fold((0, 0), |(todos, files), t| (todos + t.len(), files + 1))
    }

    /// The rows of the tree, by path, the TODOs of a collapsed file hidden: those whose text,
    /// or the path of their file, holds `filter` (any case); all of them for an empty filter.
    pub fn filtered_rows<'a>(&'a self, collapsed: &HashSet<PathBuf>, filter: &str) -> Vec<Row<'a>> {
        let filter = filter.trim().to_lowercase();
        let mut rows = Vec::new();
        for (path, todos) in self.files.iter() {
            let file_matches =
                filter.is_empty() || path.to_string_lossy().to_lowercase().contains(&filter);
            let shown: Vec<&Todo> = todos
                .iter()
                .filter(|t| file_matches || t.text.to_lowercase().contains(&filter))
                .collect();
            if shown.is_empty() {
                continue;
            }
            rows.push(Row::File(path, shown.len()));
            if !collapsed.contains(path) {
                rows.extend(shown.into_iter().map(|todo| Row::Item(path, todo)));
            }
        }
        rows
    }

    /// The TODOs of a file read again: a saved file replaces what the scan found.
    pub fn update_file(&mut self, path: PathBuf, todos: Vec<Todo>) {
        self.files.insert(path, todos);
    }

    /// A file found by the scan, unless a save got there first and is more recent.
    fn scanned(&mut self, path: PathBuf, todos: Vec<Todo>) {
        self.files.entry(path).or_insert(todos);
    }
}

#[derive(Default)]
pub struct TodoPlugin {
    root: Option<PathBuf>,
    found: Arc<Mutex<Found>>,
    cancel: Option<Arc<AtomicBool>>,
    /// The project was read once: saves update the list from then on.
    started: bool,
    collapsed: HashSet<PathBuf>,
    selected: Option<(PathBuf, usize)>,
    filter: String,
    /// The [`patterns::generation`] the scan used: the project is read again after a change.
    patterns: u64,
}

impl TodoPlugin {
    fn start(&mut self, ctx: &egui::Context, root: PathBuf) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        let found = Arc::new(Mutex::new(Found::default()));
        self.found = found.clone();
        self.started = true;
        self.patterns = patterns::generation();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancel = Some(cancel.clone());
        let ctx = ctx.clone();
        thread::spawn(move || {
            scan::scan_project(&root, &cancel, |path, todos| {
                if let Ok(mut f) = found.lock() {
                    f.scanned(path, todos);
                }
                ctx.request_repaint();
            });
            if let Ok(mut f) = found.lock() {
                f.done = true;
            }
            ctx.request_repaint();
        });
    }

    fn found(&self) -> std::sync::MutexGuard<'_, Found> {
        self.found.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The color IntelliJ gives to TODO comments.
fn todo_color(dark: bool) -> Color32 {
    if dark {
        Color32::from_rgb(0xA8, 0xC0, 0x23)
    } else {
        Color32::from_rgb(0x00, 0x8D, 0xDE)
    }
}

impl BuiltinPlugin for TodoPlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        "todo"
    }
    fn name(&self) -> &'static str {
        tr!("todo.todo")
    }
    fn description(&self) -> &'static str {
        tr!("todo.list_todo_fixme_comments_project")
    }
    fn icon(&self) -> &'static str {
        "todo"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        // Another project: what was found is for the previous one.
        if self.root.as_deref() != Some(host.root()) {
            if let Some(cancel) = self.cancel.take() {
                cancel.store(true, Ordering::Relaxed);
            }
            self.root = Some(host.root().to_path_buf());
            self.found = Arc::default();
            self.started = false;
            self.collapsed.clear();
            self.selected = None;
        }
        // Other patterns: what was found is no longer what the window lists.
        if self.started
            && self.patterns != patterns::generation()
            && let Some(root) = self.root.clone()
        {
            self.start(ctx, root);
        }
    }

    fn file_saved(&mut self, path: &Path) {
        let Some(root) = &self.root else {
            return;
        };
        if self.started && scan::scanned(root, path) {
            let todos = scan::todos_of(path);
            self.found().update_file(path.to_path_buf(), todos);
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        let root = host.root().to_path_buf();
        if !self.started {
            self.start(ui.ctx(), root.clone());
        }
        let ((todos, files), done) = {
            let found = self.found();
            (found.counts(), found.done)
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if ui::icon_button(ui, "refresh", tr!("todo.refresh")).clicked() {
                self.start(ui.ctx(), root.clone());
            }
            let summary = if done {
                trf!("todo.item_s_file_s", todos = todos, files = files)
            } else {
                trf!("todo.searching_item_s_file_s", todos = todos, files = files)
            };
            ui.label(RichText::new(summary).small().color(t.text_secondary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.filter)
                        .hint_text(tr!("todo.filter"))
                        .desired_width(180.0),
                );
            });
        });
        if done && todos == 0 {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr!("todo.no_todo_project")).color(t.text_secondary))
            });
            return;
        }
        let color = todo_color(t.dark);
        let mut open: Option<(PathBuf, usize, usize, usize)> = None;
        let mut toggle: Option<PathBuf> = None;
        {
            let found = self.found.lock().unwrap_or_else(|e| e.into_inner());
            let rows = found.filtered_rows(&self.collapsed, &self.filter);
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for row in &rows[range] {
                        match *row {
                            Row::File(path, n) => {
                                let (rect, response) = ui::row(ui, false);
                                ui::paint_chevron(
                                    ui,
                                    egui::pos2(rect.left() + 12.0, rect.center().y),
                                    !self.collapsed.contains(path),
                                );
                                let name = path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().into_owned())
                                    .unwrap_or_default();
                                let end = ui::paint_text(
                                    ui,
                                    rect,
                                    rect.left() + 26.0,
                                    &name,
                                    t.text,
                                    ui::semibold(12.5),
                                );
                                let folder = path
                                    .strip_prefix(&root)
                                    .ok()
                                    .and_then(|p| p.parent())
                                    .map(|p| p.display().to_string())
                                    .unwrap_or_default();
                                let end = ui::paint_text(
                                    ui,
                                    rect,
                                    end + 8.0,
                                    &folder,
                                    t.text_secondary,
                                    FontId::proportional(12.0),
                                );
                                ui::paint_text(
                                    ui,
                                    rect,
                                    end + 8.0,
                                    &n.to_string(),
                                    t.text_secondary,
                                    FontId::proportional(12.0),
                                );
                                if response.clicked() {
                                    toggle = Some(path.to_path_buf());
                                }
                            }
                            Row::Item(path, todo) => {
                                let selected = self
                                    .selected
                                    .as_ref()
                                    .is_some_and(|(p, l)| p == path && *l == todo.line);
                                let (rect, response) = ui::row(ui, selected);
                                ui::paint_text(
                                    ui,
                                    rect,
                                    rect.left() + 34.0,
                                    &format!("{}", todo.line + 1),
                                    t.line_number,
                                    FontId::monospace(12.0),
                                );
                                // The word in bold, the rest of the comment after it.
                                let chars: Vec<char> = todo.text.chars().collect();
                                let split = todo.length.min(chars.len());
                                let mut job = LayoutJob::default();
                                let plain = TextFormat::simple(FontId::monospace(12.5), color);
                                job.append(
                                    &chars[..split].iter().collect::<String>(),
                                    0.0,
                                    TextFormat {
                                        font_id: ui::semibold(12.5),
                                        ..plain.clone()
                                    },
                                );
                                job.append(&chars[split..].iter().collect::<String>(), 0.0, plain);
                                let galley = ui.fonts_mut(|f| f.layout_job(job));
                                let at = egui::pos2(
                                    rect.left() + 74.0,
                                    rect.center().y - galley.size().y / 2.0,
                                );
                                ui.painter().with_clip_rect(rect).galley(at, galley, color);
                                if response.clicked() {
                                    self.selected = Some((path.to_path_buf(), todo.line));
                                    open = Some((
                                        path.to_path_buf(),
                                        todo.line,
                                        todo.column,
                                        todo.length,
                                    ));
                                }
                            }
                        }
                    }
                });
        }
        if let Some(path) = toggle
            && !self.collapsed.remove(&path)
        {
            self.collapsed.insert(path);
        }
        if let Some((path, line, column, length)) = open {
            host.open_at(path, line, column, length);
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/todo/mod_tests.rs"]
mod tests;
