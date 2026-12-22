//! Run with Coverage, as in IntelliJ: tests or a run configuration run with their coverage tool
//! (cargo-llvm-cov, Vitest, Jest, Node.js, Bun, c8, pytest-cov, coverage.py, JaCoCo, the cover
//! profiles of Go, coverlet and dotnet-coverage for .NET, LLVM or gcovr for C and C++), then the
//! lines that ran are green in the gutter of the editor, those that did not red, those with a
//! branch never taken yellow, and the Coverage window lists the files and folders with the share
//! of their lines and branches that ran.
//!
//! The Tests window runs the tests (`Request::coverage`) and hands the report here with
//! [`deliver`]; a run configuration runs in its console, and the report is read once it ends.

pub mod model;
pub mod native;
pub mod parse;
pub mod watch;
pub mod wrap;

use crate::plugins::builtin::{BuiltinPlugin, Command, CoverMark, Dock, Host, ToolWindow};
use crate::plugins::builtins::mcp::quality::{coverage as quality_coverage, lcov::Coverage};
use eframe::egui::{self, FontId, RichText};
use model::{Report, Row, Sort};
use parse::Format;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
};
use watch::{End, RunWatch};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "coverage.report",
    title: crate::i18n::Text("coverage.coverage"),
    icon: "coverage",
    dock: Dock::Right,
    shortcut: "",
}];

const ROW_HEIGHT: f32 = 22.0;

/// The report a run with coverage writes, and how to read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    /// The files it writes, as the IDE reads them: one, or one per module (JaCoCo). A folder
    /// stands for the newest report written in it (coverlet writes in a new folder each run).
    pub reports: Vec<PathBuf>,
    pub format: Format,
    /// The folder the relative paths of the report start from.
    pub base: PathBuf,
    /// What to install when no report was written.
    pub hint: String,
}

/// The reports of the runs of tests that ended, which the plugin takes at its next frame.
static INBOX: Mutex<Vec<(Spec, String)>> = Mutex::new(Vec::new());

/// A run of tests with coverage ended: its report is to be read and shown.
pub fn deliver(spec: Spec, title: String) {
    INBOX
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push((spec, title));
}

/// Reads the reports of a run, in the background.
pub fn load(spec: &Spec, title: String) -> Result<Report, String> {
    let mut coverage = Coverage::default();
    let mut read = false;
    for path in &spec.reports {
        let newest;
        let path = match path.is_dir() {
            true => match newest_report(path) {
                Some(found) => {
                    newest = found;
                    &newest
                }
                None => continue,
            },
            false => path,
        };
        // PowerShell may write a report it redirects in UTF-16.
        let Some(text) = std::fs::read(path)
            .ok()
            .and_then(|bytes| crate::features::profiler::text_of(&bytes).ok())
        else {
            continue;
        };
        read = true;
        let format = Format::of(path, &text).unwrap_or(spec.format);
        let base = match format {
            Format::Jacoco => parse::module_of(path),
            // A cover profile opened from the project tree: its module is around it.
            Format::GoCover if parse::go_module(&spec.base).is_none() => {
                path.parent().unwrap_or(&spec.base).to_path_buf()
            }
            _ => spec.base.clone(),
        };
        coverage.merge(parse::read(&text, format, &base));
    }
    if !read {
        return Err(trf!("coverage.no_report_written", hint = spec.hint));
    }
    if coverage.is_empty() {
        return Err(tr!("coverage.empty_report").into());
    }
    Ok(Report::new(title, &coverage))
}

/// The newest report of coverage in a folder or its subfolders (`<guid>/coverage.cobertura.xml`).
pub fn newest_report(dir: &Path) -> Option<PathBuf> {
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    let mut stack = vec![(dir.to_path_buf(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 3 {
                    stack.push((path, depth + 1));
                }
            } else if is_report(&path) {
                let modified = entry.metadata().and_then(|m| m.modified());
                found.push((modified.unwrap_or(std::time::UNIX_EPOCH), path));
            }
        }
    }
    found.into_iter().max_by_key(|(at, _)| *at).map(|(_, p)| p)
}

#[derive(Default)]
pub struct CoveragePlugin {
    root: PathBuf,
    ctx: egui::Context,
    report: Option<Arc<Report>>,
    loading: Option<Receiver<Result<Report, String>>>,
    error: Option<String>,
    /// A run configuration started with coverage, in its console: its report is read once it
    /// ends.
    watch: Option<(RunWatch, Spec)>,
    /// The bars of the gutter are hidden (the eye of the window).
    hidden: bool,
    marks: HashMap<PathBuf, Option<Arc<[CoverMark]>>>,
    /// The shares shown after the names of the project tree.
    labels: model::Labels,
    collapsed: HashSet<PathBuf>,
    sort: Sort,
    selected: Option<PathBuf>,
    /// The window is to be shown at the next frame.
    show: bool,
}

impl CoveragePlugin {
    fn start_loading(&mut self, spec: Spec, title: String) {
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(load(&spec, title));
            ctx.request_repaint();
        });
        self.loading = Some(rx);
        self.error = None;
        self.show = true;
    }

    fn set_report(&mut self, report: Report) {
        self.labels = model::Labels::new(&report);
        self.report = Some(Arc::new(report));
        self.marks.clear();
        self.error = None;
        self.hidden = false;
    }

    fn clear(&mut self) {
        self.report = None;
        self.marks.clear();
        self.labels = model::Labels::default();
        self.error = None;
        self.watch = None;
        self.collapsed.clear();
    }

    /// Runs the configuration of the run widget, or the current file, with coverage.
    fn run_selected(&mut self, host: &mut dyn Host) {
        let root = host.root().to_path_buf();
        let (name, command, folder) = match host.selected_run() {
            Some(selected) => selected,
            None => match host.active_file().and_then(|f| file_command(&f, &root)) {
                Some(found) => found,
                None => {
                    host.balloon(
                        tr!("coverage.coverage"),
                        tr!("coverage.choose_config").into(),
                        true,
                    );
                    return;
                }
            },
        };
        let dir = match folder.trim().trim_matches(['/', '\\']) {
            "" => root.clone(),
            folder => root.join(folder),
        };
        match wrap::command_line(&command, &dir, &root) {
            Ok((line, spec)) => {
                let name = trf!("coverage.config_with_coverage", name = name);
                let line = crate::plugins::line_in(&dir, &root, line);
                let watch = RunWatch::new(name.clone(), spec.reports.clone());
                self.watch = Some((watch, spec));
                self.error = None;
                host.run_configuration(name, line);
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.show = true;
                host.balloon(tr!("coverage.coverage"), error, true);
            }
        }
    }

    /// Looks whether the run configuration started with coverage ended and wrote its report.
    fn poll_watch(&mut self, host: &mut dyn Host) {
        let Some((watch, _)) = &mut self.watch else {
            return;
        };
        let Some(end) = watch.poll(&self.ctx, host) else {
            return;
        };
        let (watch, spec) = self.watch.take().expect("watched");
        match end {
            End::Written => self.start_loading(spec, watch.name),
            End::Missing => {
                self.error = Some(trf!("coverage.no_report_written", hint = spec.hint));
                self.show = true;
            }
            End::GaveUp => {}
        }
    }

    fn marks_of(&mut self, path: &Path) -> Option<Arc<[CoverMark]>> {
        let report = self.report.as_ref()?;
        if self.hidden {
            return None;
        }
        self.marks
            .entry(path.to_path_buf())
            .or_insert_with(|| report.find(path).map(|f| model::marks(f).into()))
            .clone()
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = crate::ui::theme(ui.ctx());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if crate::ui::icon_button(ui, "run", tr!("coverage.run_with_coverage")).clicked() {
                self.run_selected(host);
            }
            if crate::ui::icon_button(ui, "refresh", tr!("coverage.load_existing")).clicked() {
                self.load_existing(host);
            }
            let some = self.report.is_some();
            let (icon, tip) = match self.hidden {
                true => ("show", tr!("coverage.show_in_editor")),
                false => ("hide", tr!("coverage.hide_in_editor")),
            };
            if crate::ui::icon_button_enabled(ui, icon, some, tip).clicked() {
                self.hidden = !self.hidden;
            }
            if crate::ui::icon_button_enabled(ui, "close", some, tr!("coverage.close_report"))
                .clicked()
            {
                self.clear();
            }
            if let Some(report) = &self.report {
                let total = report.total();
                let summary = trf!(
                    "coverage.summary",
                    title = report.title,
                    lines = model::shown(total.line_percent()),
                    branches = model::shown(total.branch_percent())
                );
                ui.label(RichText::new(summary).small().color(t.text_secondary));
            }
        });
    }

    fn load_existing(&mut self, host: &mut dyn Host) {
        let root = host.root().to_path_buf();
        match quality_coverage::load_existing(&root) {
            Some(coverage) => {
                let title = tr!("coverage.existing_report").to_string();
                self.set_report(Report::new(title, &coverage));
                self.show = true;
            }
            None => self.error = Some(tr!("coverage.no_existing_report").into()),
        }
    }

    fn tree(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = crate::ui::theme(ui.ctx());
        let Some(report) = self.report.clone() else {
            return;
        };
        let root = host.root().to_path_buf();
        // The header: a click on a column sorts by it.
        ui.horizontal(|ui| {
            let mut sort = |ui: &mut egui::Ui, label: &str, by: Sort| {
                let text = RichText::new(label).small().color(match self.sort == by {
                    true => t.text,
                    false => t.text_secondary,
                });
                if ui
                    .add(egui::Label::new(text).sense(egui::Sense::click()))
                    .clicked()
                {
                    self.sort = by;
                }
            };
            sort(ui, tr!("coverage.element"), Sort::Name);
            ui.add_space(12.0);
            sort(ui, tr!("coverage.sort_by_coverage"), Sort::Coverage);
        });
        let rows = model::rows(&report, &root, &self.collapsed, self.sort);
        let mut toggle: Option<PathBuf> = None;
        let mut open: Option<PathBuf> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in &rows[range] {
                    let selected = self.selected.as_ref() == Some(&row.path);
                    let (rect, response) = crate::ui::row(ui, selected);
                    self.paint_row(ui, rect, row, &t);
                    if response.clicked() {
                        self.selected = Some(row.path.clone());
                        match row.dir {
                            true => toggle = Some(row.path.clone()),
                            false => open = Some(row.path.clone()),
                        }
                    }
                }
            });
        if let Some(path) = toggle
            && !self.collapsed.remove(&path)
        {
            self.collapsed.insert(path);
        }
        if let Some(path) = open {
            host.open_file(path);
        }
    }

    fn paint_row(&self, ui: &egui::Ui, rect: egui::Rect, row: &Row, t: &crate::ui::Theme) {
        let indent = rect.left() + 8.0 + row.depth as f32 * 16.0;
        if row.dir {
            crate::ui::paint_chevron(
                ui,
                egui::pos2(indent + 6.0, rect.center().y),
                !self.collapsed.contains(&row.path),
            );
        }
        let font = match row.dir {
            true => crate::ui::semibold(12.5),
            false => FontId::proportional(12.5),
        };
        let name_rect = rect.with_max_x(rect.right() - 120.0);
        crate::ui::paint_text(ui, name_rect, indent + 16.0, &row.name, t.text, font);
        let percent = row.stats.line_percent();
        let color = model::percent_color(percent).unwrap_or(t.text_secondary);
        let painter = ui.painter();
        painter.text(
            egui::pos2(rect.right() - 64.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            model::shown(percent),
            FontId::proportional(12.0),
            color,
        );
        painter.text(
            egui::pos2(rect.right() - 10.0, rect.center().y),
            egui::Align2::RIGHT_CENTER,
            model::shown(row.stats.branch_percent()),
            FontId::proportional(12.0),
            t.text_secondary,
        );
    }
}

/// The command that runs a file by itself, for Run with Coverage and Profile without a
/// configuration: its name, the command and the folder it runs in (empty: the root). A file of
/// Go runs with its package (`go run .` in its folder), a file of C# with its project.
pub fn file_command(path: &Path, root: &Path) -> Option<(String, String, String)> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    let extension = path.extension()?.to_string_lossy().to_lowercase();
    let file = crate::project::simplify(path)
        .to_string_lossy()
        .into_owned();
    let quoted = format!("\"{file}\"");
    let mut folder = String::new();
    let command = match extension.as_str() {
        "py" => format!("python {quoted}"),
        "js" | "mjs" | "cjs" => format!("node {quoted}"),
        "go" => {
            folder = path.parent()?.to_string_lossy().into_owned();
            "go run .".to_string()
        }
        "cs" => {
            let project = crate::languages::csharp::project_of(path, root)?;
            let project = crate::project::simplify(&project);
            format!("dotnet run --project \"{}\"", project.to_string_lossy())
        }
        _ => return None,
    };
    Some((name, command, folder))
}

/// A file of coverage the window can show.
fn is_report(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name.ends_with(".info") && name.contains("lcov")
        || name.ends_with(".lcov")
        || name == "jacoco.xml"
        || name == "jacocotestreport.xml"
        || name == "coverage.xml"
        || name.starts_with("cobertura") && name.ends_with(".xml")
        || name.ends_with(".cobertura.xml")
        || name == "coverage.out"
        || name == "cover.out"
        || name.ends_with(".coverprofile")
}

impl BuiltinPlugin for CoveragePlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        "coverage"
    }
    fn name(&self) -> &'static str {
        tr!("coverage.coverage")
    }
    fn description(&self) -> &'static str {
        tr!("coverage.description")
    }
    fn icon(&self) -> &'static str {
        "coverage"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.ctx = ctx.clone();
        if self.root != host.root() {
            *self = Self {
                root: host.root().to_path_buf(),
                ctx: ctx.clone(),
                ..Self::default()
            };
            INBOX.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
        let delivered: Vec<(Spec, String)> =
            std::mem::take(&mut *INBOX.lock().unwrap_or_else(|e| e.into_inner()));
        if let Some((spec, title)) = delivered.into_iter().last() {
            self.start_loading(spec, title);
        }
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            self.loading = None;
            match result {
                Ok(report) => self.set_report(report),
                Err(error) => self.error = Some(error),
            }
        }
        self.poll_watch(host);
        if std::mem::take(&mut self.show) {
            host.show_tool_window(&TOOL_WINDOWS[0]);
        }
    }

    fn commands(&self) -> Vec<Command> {
        let mut all = vec![
            Command {
                id: "run",
                label: tr!("coverage.run_with_coverage").into(),
            },
            Command {
                id: "load",
                label: tr!("coverage.load_existing").into(),
            },
        ];
        if self.report.is_some() {
            all.push(Command {
                id: "toggle",
                label: match self.hidden {
                    true => tr!("coverage.show_in_editor").into(),
                    false => tr!("coverage.hide_in_editor").into(),
                },
            });
        }
        all
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "run" => self.run_selected(host),
            "load" => self.load_existing(host),
            "toggle" => self.hidden = !self.hidden,
            _ => {}
        }
    }

    fn file_commands(&self, path: &Path) -> Vec<Command> {
        match is_report(path) {
            true => vec![Command {
                id: "show",
                label: tr!("coverage.show_report").into(),
            }],
            false => Vec::new(),
        }
    }

    fn run_file_command(&mut self, id: &str, path: &Path, host: &mut dyn Host) {
        if id == "show" {
            let spec = Spec {
                reports: vec![path.to_path_buf()],
                format: Format::Lcov,
                base: host.root().to_path_buf(),
                hint: String::new(),
            };
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.start_loading(spec, title);
        }
    }

    fn coverage_marks(&mut self, path: &Path) -> Option<Arc<[CoverMark]>> {
        self.marks_of(path)
    }

    fn tree_label(&self, path: &Path) -> Option<(String, egui::Color32)> {
        // Hidden with the bars of the editor (the eye of the window).
        match self.hidden {
            true => None,
            false => self.labels.get(path),
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = crate::ui::theme(ui.ctx());
        self.toolbar(ui, host);
        if let Some(error) = &self.error {
            ui.add_space(6.0);
            ui.label(RichText::new(error).color(t.error));
        }
        if self.loading.is_some() {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr!("coverage.reading")).color(t.text_secondary));
            });
        } else if let Some((watch, _)) = &self.watch {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.spinner();
                let text = trf!("coverage.waiting", name = watch.name);
                ui.label(RichText::new(text).color(t.text_secondary));
            });
        }
        if self.report.is_none() {
            if self.error.is_none() && self.loading.is_none() && self.watch.is_none() {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr!("coverage.no_report_yet")).color(t.text_secondary))
                });
            }
            return;
        }
        self.tree(ui, host);
    }
}

#[cfg(test)]
#[path = "../../../test/features/coverage/mod_tests.rs"]
mod tests;
