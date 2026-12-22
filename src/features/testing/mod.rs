//! Running the tests of the project: an icon next to each test of the editor, and the Tests
//! tool window (Alt+4) with the results as a tree, the output, and what failed to run again.

pub mod command;
pub mod modules;
pub mod report;
pub mod results;
pub mod run;
pub mod targets;
mod view;

use crate::plugins::builtin::{BuiltinPlugin, Command, Dock, Host, RunMark, RunState, ToolWindow};
use crate::project::simplify;
use command::{Pick, Request};
use eframe::egui;
use report::{Case, Status};
use results::Results;
use run::{Event, Run};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::mpsc::TryRecvError,
    time::{Duration, Instant},
};
use targets::{Kind, Target};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "testing.results",
    title: crate::i18n::Text("testing.tests"),
    icon: "run",
    dock: Dock::Bottom,
    shortcut: "Alt+4",
}];

/// Beyond this size, a text is read again once the typing pauses.
const LARGE: usize = 200_000;
const PAUSE: Duration = Duration::from_millis(300);
/// More picks than this would not fit in a command: their files run whole.
const MAX_PICKS: usize = 100;

/// What can be run in the active file, kept until its text changes.
struct Found {
    path: PathBuf,
    text: u64,
    at: Instant,
    targets: Vec<Target>,
    /// The state of each target, for this revision of the statuses.
    marks: Vec<RunMark>,
    revision: u64,
}

#[derive(Default)]
pub struct TestingPlugin {
    root: PathBuf,
    ctx: egui::Context,
    run: Option<Run>,
    results: Option<Results>,
    /// The last run, for Rerun.
    last: Option<Request>,
    /// How the tests of each file ended the last time they ran, whatever the run. The paths are
    /// the simple ones the runners write, not the canonical ones of the IDE (`\\?\C:\…`).
    statuses: HashMap<PathBuf, HashMap<Vec<String>, Status>>,
    /// Goes up with every change of `statuses` and of the run.
    revision: u64,
    found: Option<Found>,
    view: view::View,
}

impl TestingPlugin {
    fn start(&mut self, mut request: Request, host: &mut dyn Host) {
        // Many programs do not understand the canonical paths of Windows.
        request.root = simplify(&request.root);
        request.near = request.near.as_deref().map(simplify);
        for pick in &mut request.picks {
            pick.file = simplify(&pick.file);
        }
        // A file that could not be saved would run as it was: the save says why.
        if !host.save_files() {
            return;
        }
        self.run = None;
        for pick in &request.picks {
            if let Some(known) = self.statuses.get_mut(&pick.file) {
                known.retain(|path, _| !report::belongs(path, &pick.path, pick.many));
            }
        }
        if request.picks.is_empty() {
            self.statuses.clear();
        }
        self.revision += 1;
        self.results = Some(Results::new(request.title.clone()));
        self.view.reset();
        let ctx = self.ctx.clone();
        self.run = Some(Run::start(request.clone(), move || ctx.request_repaint()));
        self.last = Some(request);
        host.show_tool_window(&TOOL_WINDOWS[0]);
    }

    /// Takes what the run told since the last frame.
    fn poll(&mut self) {
        let (Some(run), Some(results)) = (&self.run, &mut self.results) else {
            return;
        };
        let mut over = false;
        loop {
            match run.next() {
                Ok(Event::Started(dir)) => results.dir = dir,
                Ok(Event::Line(line)) => results.line(line),
                Ok(Event::Total(count)) => results.total += count,
                Ok(Event::Cases(cases)) => {
                    for case in cases {
                        if let Some(file) = &case.file {
                            self.statuses
                                .entry(file.clone())
                                .or_default()
                                .insert(case.path.clone(), case.status);
                        }
                        results.add(case);
                    }
                    self.revision += 1;
                }
                Ok(Event::Ended(code)) => {
                    results.code = code;
                    results.stopped = code.is_none();
                    over = true;
                }
                Ok(Event::Failed(error)) => {
                    results.error = Some(error);
                    over = true;
                }
                Ok(Event::Coverage(spec)) => {
                    crate::features::coverage::deliver(spec, results.title.clone());
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    over = true;
                    break;
                }
            }
        }
        if over {
            results.end();
            self.view.ended(results);
            self.run = None;
            self.revision += 1;
        }
    }

    fn stop(&mut self) {
        if let Some(run) = &self.run {
            run.stop();
        }
    }

    fn rerun(&mut self, host: &mut dyn Host) {
        if let Some(request) = self.last.clone() {
            self.start(request, host);
        }
    }

    fn rerun_failed(&mut self, host: &mut dyn Host) {
        let failed: Vec<&Case> = self
            .results
            .iter()
            .flat_map(|r| &r.cases)
            .filter(|c| c.status == Status::Failed)
            .collect();
        let picks = picks(&failed);
        if !picks.is_empty() {
            let title = tr!("testing.failed_tests").to_string();
            self.start_picks(picks, title, host);
        }
    }

    fn start_picks(&mut self, picks: Vec<Pick>, title: String, host: &mut dyn Host) {
        self.start_with(picks, title, false, host);
    }

    /// Runs the picks, with coverage or not.
    fn start_with(&mut self, picks: Vec<Pick>, title: String, coverage: bool, host: &mut dyn Host) {
        let request = Request {
            root: host.root().to_path_buf(),
            near: host.active_file(),
            picks,
            title,
            coverage,
        };
        self.start(request, host);
    }

    fn run_project(&mut self, host: &mut dyn Host, coverage: bool) {
        let title = tr!("testing.all_tests").to_string();
        self.start_with(Vec::new(), title, coverage, host);
    }

    fn run_file(&mut self, path: &Path, host: &mut dyn Host, coverage: bool) {
        let title = file_name(path);
        let pick = Pick {
            file: path.to_path_buf(),
            path: Vec::new(),
            suite: true,
            many: false,
            id: None,
        };
        self.start_with(vec![pick], title, coverage, host);
    }

    /// The test or the group around the caret, else the file.
    fn run_at_caret(&mut self, host: &mut dyn Host, coverage: bool) {
        let Some((path, line)) = host
            .editor_state()
            .and_then(|s| Some((s.path?, s.line.saturating_sub(1))))
        else {
            return;
        };
        let target = self
            .targets_of(&path)
            .iter()
            .rfind(|t| t.line <= line && t.kind != Kind::Main)
            .cloned();
        match target {
            Some(target) => self.run_target(&path, &target, host, coverage),
            None => self.run_file(&path, host, coverage),
        }
    }

    fn run_target(&mut self, path: &Path, target: &Target, host: &mut dyn Host, coverage: bool) {
        if target.kind == Kind::Main {
            return run_main(path, target, host);
        }
        let pick = Pick {
            file: path.to_path_buf(),
            path: target.path.clone(),
            suite: target.kind == Kind::Suite,
            many: target.many,
            id: None,
        };
        self.start_with(vec![pick], target.name().to_string(), coverage, host);
    }

    fn targets_of(&self, path: &Path) -> &[Target] {
        let path = simplify(path);
        self.found
            .as_ref()
            .filter(|f| f.path == path)
            .map_or(&[], |f| &f.targets)
    }

    fn marks(&self, path: &Path, targets: &[Target]) -> Vec<RunMark> {
        let known = self.statuses.get(path);
        let running = self.run.is_some();
        let asked = self.last.as_ref().map_or(&[][..], |l| &l.picks);
        targets
            .iter()
            .map(|target| {
                let status = known
                    .into_iter()
                    .flatten()
                    .filter(|(case, _)| report::belongs(case, &target.path, target.many))
                    .map(|(_, status)| *status)
                    .reduce(results::worst);
                // It was asked for, or it is in what was.
                let waited = running
                    && target.kind != Kind::Main
                    && (asked.iter()).any(|p| p.file == path && target.path.starts_with(&p.path));
                RunMark {
                    line: target.line,
                    label: match target.kind {
                        Kind::Main => trf!("testing.run_program", name = file_name(path)),
                        _ => trf!("testing.run_test", name = target.name()),
                    },
                    state: match status {
                        Some(Status::Failed) => RunState::Failed,
                        _ if waited && (status.is_none() || target.kind == Kind::Suite) => {
                            RunState::Running
                        }
                        Some(Status::Passed) => RunState::Passed,
                        _ => RunState::New,
                    },
                }
            })
            .collect()
    }

    fn applies_to(&self, path: &Path) -> bool {
        (self.targets_of(path).iter()).any(|t| t.kind != Kind::Main)
    }
}

/// The cases to run again, or their files when there are too many of them.
fn picks(cases: &[&Case]) -> Vec<Pick> {
    let whole = cases.len() > MAX_PICKS;
    let mut out: Vec<Pick> = Vec::new();
    for case in cases {
        let Some(file) = case.file.clone() else {
            continue;
        };
        let pick = if whole || case.path.is_empty() {
            Pick {
                file,
                path: Vec::new(),
                suite: true,
                many: false,
                id: None,
            }
        } else {
            Pick {
                file,
                path: case.path.clone(),
                suite: false,
                many: false,
                id: Some(case.id.clone()),
            }
        };
        if !out.contains(&pick) {
            out.push(pick);
        }
    }
    out
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Runs the program whose `main` has the icon, in a terminal as the other programs.
fn run_main(path: &Path, target: &Target, host: &mut dyn Host) {
    let root = simplify(host.root());
    let path = &simplify(path);
    let extension = path.extension().unwrap_or_default();
    if extension == "rs"
        && let Some((dir, args)) = command::cargo_program(path, &root)
    {
        if host.save_files() {
            let line = crate::plugins::command_in(&dir, &root, "cargo", &args);
            host.run_configuration(format!("cargo {}", args.join(" ")), line);
        }
        return;
    }
    if extension == "go"
        && let Some(dir) = path.parent()
    {
        // The package of the file, all its files: `go run .` in its folder.
        if host.save_files() {
            let args = vec!["run".to_string(), ".".to_string()];
            let line = crate::plugins::command_in(dir, &root, "go", &args);
            host.run_configuration("go run .".into(), line);
        }
        return;
    }
    if extension == "java"
        && let Some((dir, program, args)) = command::maven_program(path, &target.path, &root)
    {
        if host.save_files() {
            let line = crate::plugins::command_in(&dir, &root, &program, &args);
            host.run_configuration(target.path[0].clone(), line);
        }
        return;
    }
    if (extension == "kt" || extension == "kts")
        && let Some((name, line)) = kotlin_program(path, &root)
    {
        if host.save_files() {
            host.run_configuration(name, line);
        }
        return;
    }
    if extension == "cs"
        && let Some(project) = crate::languages::csharp::project_of(path, &root)
    {
        crate::languages::csharp::run_project(&project, host);
        return;
    }
    if matches!(crate::project::language(path), "c" | "cpp") {
        return crate::languages::cpp::run_program(path, host);
    }
    host.run_active_file();
}

/// How to run the `main` of a Kotlin file: `gradle run` in a module with the `application`
/// plugin, else compiled by `kotlinc` and run by `java`. The name of the run and its command.
fn kotlin_program(path: &Path, root: &Path) -> Option<(String, String)> {
    use crate::plugins::builtins::gradle;
    let module = path
        .ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(root))
        .find(|d| d.join("build.gradle.kts").is_file() || d.join("build.gradle").is_file());
    if let Some(module) = module {
        let build = ["build.gradle.kts", "build.gradle"]
            .iter()
            .find_map(|f| std::fs::read_to_string(module.join(f)).ok())
            .unwrap_or_default();
        if build.contains("application") {
            let top = module
                .ancestors()
                .take_while(|d| d.starts_with(root))
                .filter(|d| {
                    d.join("settings.gradle.kts").is_file() || d.join("settings.gradle").is_file()
                })
                .last()
                .unwrap_or(module);
            let mut project = String::new();
            for part in module.strip_prefix(top).ok()?.components() {
                project.push(':');
                project.push_str(&part.as_os_str().to_string_lossy());
            }
            let task = match project.is_empty() {
                true => "run".to_string(),
                false => format!("{project}:run"),
            };
            let program = gradle::program(top);
            let args = vec!["--console=plain".to_string(), task.clone()];
            return Some((
                format!("gradle {task}"),
                crate::plugins::command_in(top, root, &program, &args),
            ));
        }
    }
    let kotlinc = ["kotlinc", "kotlinc-jvm"]
        .iter()
        .find_map(|n| crate::languages::downloads::on_path(&[n]))?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    let jar = std::env::temp_dir().join(format!("atelier-{stem}.jar"));
    let jar = jar.to_string_lossy().into_owned();
    let compile = crate::plugins::shell_command(
        &kotlinc.to_string_lossy(),
        &[
            path.to_string_lossy().into_owned(),
            "-include-runtime".into(),
            "-d".into(),
            jar.clone(),
        ],
    );
    let run = crate::plugins::shell_command("java", &["-jar".into(), jar]);
    // Run only once it compiled.
    let line = if cfg!(windows) {
        format!("{compile}; if ($?) {{ {run} }}")
    } else {
        format!("{compile} && {run}")
    };
    Some((format!("kotlinc {stem}.kt"), line))
}

impl BuiltinPlugin for TestingPlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        "testing"
    }
    fn name(&self) -> &'static str {
        tr!("testing.tests")
    }
    fn description(&self) -> &'static str {
        tr!("testing.description")
    }
    fn icon(&self) -> &'static str {
        "run"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.ctx = ctx.clone();
        if self.root != host.root() {
            // The tests of another project: the run stops with it.
            *self = Self {
                root: host.root().to_path_buf(),
                ctx: ctx.clone(),
                revision: self.revision + 1,
                ..Self::default()
            };
        }
        self.poll();
    }

    fn shortcuts(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let pressed = |id| crate::keymap::pressed(ctx, id);
        if pressed("run.test_at_caret") {
            self.run_at_caret(host, false);
        }
        if self.last.is_some() && pressed("run.rerun") {
            self.rerun(host);
        }
        // Else it stops the program of the terminal.
        if self.run.is_some() && pressed("run.stop") {
            self.stop();
        }
    }

    fn commands(&self) -> Vec<Command> {
        // The name, then the shortcut in effect.
        let label = |name: &str, action| match crate::keymap::shortcut(action) {
            keys if keys.is_empty() => name.to_string(),
            keys => format!("{name}  {keys}"),
        };
        let mut all = vec![
            Command {
                id: "caret",
                label: label(tr!("testing.run_at_caret"), "run.test_at_caret"),
            },
            Command {
                id: "all",
                label: tr!("testing.run_all").into(),
            },
            Command {
                id: "caret_coverage",
                label: tr!("testing.run_at_caret_with_coverage").into(),
            },
            Command {
                id: "all_coverage",
                label: tr!("testing.run_all_with_coverage").into(),
            },
        ];
        if self.last.is_some() {
            all.push(Command {
                id: "rerun",
                label: label(tr!("testing.rerun"), "run.rerun"),
            });
            all.push(Command {
                id: "failed",
                label: tr!("testing.rerun_failed").into(),
            });
        }
        all
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "caret" => self.run_at_caret(host, false),
            "all" => self.run_project(host, false),
            "caret_coverage" => self.run_at_caret(host, true),
            "all_coverage" => self.run_project(host, true),
            "rerun" => self.rerun(host),
            "failed" => self.rerun_failed(host),
            "file" | "file_coverage" => {
                if let Some(path) = host.active_file() {
                    self.run_file(&path, host, id == "file_coverage");
                }
            }
            _ => {}
        }
    }

    fn gutter_commands(&self, path: &Path) -> Vec<Command> {
        if !self.applies_to(path) {
            return Vec::new();
        }
        vec![
            Command {
                id: "caret",
                label: tr!("testing.run_at_caret").into(),
            },
            Command {
                id: "file",
                label: tr!("testing.run_file").into(),
            },
            Command {
                id: "caret_coverage",
                label: tr!("testing.run_at_caret_with_coverage").into(),
            },
            Command {
                id: "file_coverage",
                label: tr!("testing.run_file_with_coverage").into(),
            },
        ]
    }

    fn run_marks(&mut self, path: &Path, language: &str, text: &str) -> Vec<RunMark> {
        use std::hash::BuildHasher;
        let path = &simplify(path);
        let hash = foldhash::fast::FixedState::with_seed(0).hash_one(text);
        let mut found = match self.found.take() {
            Some(found) if found.path == *path => {
                let same = found.text == hash;
                if !same && text.len() > LARGE && found.at.elapsed() < PAUSE {
                    self.ctx.request_repaint_after(PAUSE);
                    let marks = found.marks.clone();
                    self.found = Some(found);
                    return marks;
                }
                Some(found).filter(|_| same)
            }
            _ => None,
        }
        .unwrap_or_else(|| Found {
            path: path.to_path_buf(),
            text: hash,
            at: Instant::now(),
            targets: targets::find(path, language, text),
            marks: Vec::new(),
            revision: u64::MAX,
        });
        if found.revision != self.revision {
            found.marks = self.marks(path, &found.targets);
            found.revision = self.revision;
        }
        let marks = found.marks.clone();
        self.found = Some(found);
        marks
    }

    fn run_mark(&mut self, path: &Path, line: usize, host: &mut dyn Host) {
        let target = self.targets_of(path).iter().find(|t| t.line == line);
        if let Some(target) = target.cloned() {
            self.run_target(path, &target, host, false);
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let action = self.view.show(
            ui,
            self.results.as_ref(),
            self.last.is_some(),
            &simplify(host.root()),
        );
        match action {
            Some(view::Action::Rerun) => self.rerun(host),
            Some(view::Action::RerunFailed) => self.rerun_failed(host),
            Some(view::Action::RunAll) => self.run_project(host, false),
            Some(view::Action::Stop) => self.stop(),
            Some(view::Action::Run(key)) => {
                let under: Vec<&Case> = (self.results.iter())
                    .flat_map(|r| &r.cases)
                    .filter(|c| c.shown.starts_with(&key))
                    .collect();
                let picks = picks(&under);
                let title = key.last().cloned().unwrap_or_default();
                if !picks.is_empty() {
                    self.start_picks(picks, title, host);
                }
            }
            Some(view::Action::Source(index)) => {
                let case = self.results.as_ref().and_then(|r| r.cases.get(index));
                if let Some((file, line)) = case.and_then(source) {
                    host.open_at(file, line, 0, 0);
                }
            }
            Some(view::Action::Open(file, line)) => host.open_at(file, line, 0, 0),
            None => {}
        }
    }
}

/// Where a test is: its declaration in its file as it is now, else the line of the report.
fn source(case: &Case) -> Option<(PathBuf, usize)> {
    let file = case.file.clone()?;
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let targets = targets::find(&file, crate::project::language(&file), &text);
    let line = targets
        .iter()
        .find(|t| t.path.len() == case.path.len() && report::belongs(&case.path, &t.path, t.many))
        .map(|t| t.line)
        .or(case.line)
        .unwrap_or(0);
    Some((file, line))
}

#[cfg(test)]
#[path = "../../../test/features/testing/mod_tests.rs"]
mod tests;
