//! HTTP Client built-in plugin: runs the requests of `.http` and `.rest` files as the HTTP
//! Client of IntelliJ does. A run icon on each request line, Ctrl+Enter on the request under
//! the caret, the environments of `http-client.env.json`, and the responses in a tool window
//! with their history.

pub mod env;
pub mod parse;
pub mod send;

use crate::plugins::builtin::{BuiltinPlugin, Command, Dock, Host, RunMark, RunState, ToolWindow};
use crate::ui;
use eframe::egui::{self, Color32, RichText};
use parse::{HttpFile, Request, Variables};
use send::{Prepared, Response};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

/// The syntax of `.http` files, which syntect does not have.
pub const SYNTAX: &str = include_str!("http.sublime-syntax");

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "http.client",
    title: crate::i18n::Text("http.client"),
    icon: "http/icon",
    dock: Dock::Bottom,
    shortcut: "",
}];

/// The responses kept, the last ones.
const HISTORY: usize = 50;
/// How often the environment files are looked at again.
const ENV_CHECK: Duration = Duration::from_secs(2);

pub fn is_http(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "http" | "rest"))
}

/// The requests of the document last shown, by the hash of its text.
struct Parsed {
    path: PathBuf,
    hash: u64,
    file: HttpFile,
}

enum Outcome {
    Running,
    Done(Box<Response>, String),
    Failed(String),
}

/// A request sent and what came back.
struct Exchange {
    id: u64,
    path: PathBuf,
    line: usize,
    title: String,
    method: String,
    url: String,
    /// The request as it went, variables filled.
    request: String,
    outcome: Outcome,
}

impl Exchange {
    fn state(&self) -> RunState {
        match &self.outcome {
            Outcome::Running => RunState::Running,
            Outcome::Done(response, _) if response.status < 400 => RunState::Passed,
            _ => RunState::Failed,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Body,
    Headers,
    Request,
}

struct EnvCache {
    dir: PathBuf,
    checked: Instant,
    environments: env::Environments,
}

/// What a thread sends back: the response and its body to read, or what went wrong.
type Answer = (u64, Result<(Response, String), String>);

pub struct HttpPlugin {
    ctx: Option<egui::Context>,
    parsed: Option<Parsed>,
    envs: Option<EnvCache>,
    /// The environment chosen; the first one by default.
    environment: Option<String>,
    history: Vec<Exchange>,
    selected: Option<u64>,
    next_id: u64,
    tab: Tab,
    results: (Sender<Answer>, Receiver<Answer>),
    /// A run started: the window shows at the next frame.
    show: bool,
}

impl Default for HttpPlugin {
    fn default() -> Self {
        Self {
            ctx: None,
            parsed: None,
            envs: None,
            environment: None,
            history: Vec::new(),
            selected: None,
            next_id: 1,
            tab: Tab::default(),
            results: channel(),
            show: false,
        }
    }
}

fn hash(text: &str) -> u64 {
    use std::hash::BuildHasher;
    foldhash::fast::FixedState::with_seed(0).hash_one(text)
}

/// Whether a text field has the keyboard (a commit message, a search): Ctrl+Enter is its own.
fn typing(ctx: &egui::Context) -> bool {
    ctx.memory(|m| m.focused())
        .is_some_and(|id| egui::TextEdit::load_state(ctx, id).is_some())
}

impl HttpPlugin {
    /// The requests of a file: those of the editor when it shows it, else those on disk.
    fn file_of(&self, path: &Path) -> Option<HttpFile> {
        match &self.parsed {
            Some(parsed) if parsed.path == path => Some(parsed.file.clone()),
            _ => std::fs::read_to_string(path).ok().map(|t| parse::parse(&t)),
        }
    }

    fn environments(&mut self, dir: &Path, root: &Path) -> &env::Environments {
        let fresh = self.envs.as_ref().is_some_and(|cache| {
            cache.dir == dir
                && (cache.checked.elapsed() < ENV_CHECK || !cache.environments.stale(dir, root))
        });
        if fresh {
            if let Some(cache) = self.envs.as_mut()
                && cache.checked.elapsed() >= ENV_CHECK
            {
                cache.checked = Instant::now();
            }
        } else {
            self.envs = Some(EnvCache {
                dir: dir.to_path_buf(),
                checked: Instant::now(),
                environments: env::load(dir, root),
            });
        }
        let environments = &self.envs.as_ref().expect("just loaded").environments;
        let names = environments.names();
        let chosen = self.environment.as_ref().is_some_and(|e| names.contains(e));
        if !chosen {
            self.environment = names.first().cloned();
        }
        &self.envs.as_ref().expect("just loaded").environments
    }

    fn variables(&mut self, path: &Path, file: &HttpFile, root: &Path) -> Variables {
        let dir = path.parent().unwrap_or(root).to_path_buf();
        // Reads them again if they changed, and chooses the first one when none is.
        self.environments(&dir, root);
        let values = (self.envs.as_ref())
            .map(|cache| cache.environments.values(self.environment.as_deref()))
            .unwrap_or_default();
        Variables::new(&values, &file.variables)
    }

    /// Sends requests of a file, one after the other, in a thread.
    fn run(&mut self, path: &Path, requests: Vec<Request>, file: &HttpFile, host: &mut dyn Host) {
        if requests.is_empty() {
            host.notify(tr!("http.no_request").into());
            return;
        }
        let root = host.root().to_path_buf();
        let variables = self.variables(path, file, &root);
        let dir = path.parent().unwrap_or(&root).to_path_buf();
        let mut batch: Vec<(u64, Prepared)> = Vec::new();
        for request in &requests {
            let id = self.next_id;
            self.next_id += 1;
            let prepared = send::prepare(request, &variables, &dir);
            let (text, outcome) = match &prepared {
                Ok(prepared) => (prepared.text(), Outcome::Running),
                Err(error) => (String::new(), Outcome::Failed(error.clone())),
            };
            let url = prepared
                .as_ref()
                .map_or(request.url.clone(), |p| p.url.clone());
            self.history.push(Exchange {
                id,
                path: path.to_path_buf(),
                line: request.line,
                title: request.title(),
                method: request.method.clone(),
                url,
                request: text,
                outcome,
            });
            self.selected = Some(id);
            if let Ok(prepared) = prepared {
                batch.push((id, prepared));
            }
        }
        let extra = self.history.len().saturating_sub(HISTORY);
        self.history.drain(..extra);
        self.show = true;
        if batch.is_empty() {
            return;
        }
        let sender = self.results.0.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("http-client".into())
            .spawn(move || {
                for (id, prepared) in batch {
                    let result = std::panic::catch_unwind(|| {
                        send::send(&prepared).map(|response| {
                            let pretty = response.pretty_body();
                            (response, pretty)
                        })
                    })
                    .unwrap_or_else(|_| Err(tr!("http.failed").into()));
                    if sender.send((id, result)).is_err() {
                        return;
                    }
                    if let Some(ctx) = &ctx {
                        ctx.request_repaint();
                    }
                }
            });
        if let Err(error) = spawned {
            host.notify(format!("{}{error}", tr!("error_prefix")));
        }
    }

    fn run_line(&mut self, path: &Path, line: usize, host: &mut dyn Host) {
        let Some(file) = self.file_of(path) else {
            return;
        };
        let request = file.at_line(line).cloned();
        self.run(path, request.into_iter().collect(), &file, host);
    }

    fn run_at_caret(&mut self, host: &mut dyn Host) {
        let Some(path) = host.active_file().filter(|p| is_http(p)) else {
            host.notify(tr!("http.open_http_file").into());
            return;
        };
        let line = host
            .editor_state()
            .filter(|s| s.path.as_deref() == Some(path.as_path()))
            .map_or(0, |s| s.line.saturating_sub(1));
        self.run_line(&path, line, host);
    }

    fn run_all(&mut self, host: &mut dyn Host) {
        let Some(path) = host.active_file().filter(|p| is_http(p)) else {
            host.notify(tr!("http.open_http_file").into());
            return;
        };
        let Some(file) = self.file_of(&path) else {
            return;
        };
        let requests = file.requests.clone();
        self.run(&path, requests, &file, host);
    }

    fn poll(&mut self) {
        while let Ok((id, result)) = self.results.1.try_recv() {
            if let Some(exchange) = self.history.iter_mut().find(|e| e.id == id) {
                exchange.outcome = match result {
                    Ok((response, pretty)) => Outcome::Done(Box::new(response), pretty),
                    Err(error) => Outcome::Failed(error),
                };
            }
        }
    }

    /// Writes the body of a response to a file and opens it in the editor.
    fn open_in_editor(&self, exchange: &Exchange, host: &mut dyn Host) {
        let Outcome::Done(response, pretty) = &exchange.outcome else {
            return;
        };
        let extension = send::extension(response.content_type(), &response.body);
        let dir = std::env::temp_dir().join("atelier-http");
        let name: String = (exchange.title.chars())
            .map(|c| if c.is_alphanumeric() { c } else { '-' })
            .take(40)
            .collect();
        let target = dir.join(format!(
            "{}-{}.{extension}",
            name.trim_matches('-'),
            exchange.id
        ));
        let bytes = match send::is_binary(&response.body) {
            true => response.body.clone(),
            false => pretty.clone().into_bytes(),
        };
        let written = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&target, bytes));
        match written {
            Ok(()) => host.open_file(target),
            Err(error) => host.balloon(tr!("http.open_in_editor"), error.to_string(), true),
        }
    }

    /// The choice of the environment: a combo of its names.
    fn environment_combo(&mut self, ui: &mut egui::Ui, path: &Path, root: &Path) {
        let dir = path.parent().unwrap_or(root).to_path_buf();
        let names = self.environments(&dir, root).names();
        let shown = self
            .environment
            .clone()
            .unwrap_or_else(|| tr!("http.no_environment").into());
        egui::ComboBox::from_id_salt("http_environment")
            .selected_text(shown)
            .width(140.0)
            .show_ui(ui, |ui| {
                for name in names {
                    let on = self.environment.as_deref() == Some(&name);
                    if ui.selectable_label(on, &name).clicked() {
                        self.environment = Some(name);
                    }
                }
            })
            .response
            .on_hover_text(tr!("http.environment"));
    }

    fn toolbar_ui(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let active = host.active_file().filter(|p| is_http(p));
        ui.horizontal(|ui| {
            let tip = crate::keymap::tip(tr!("http.run_request"), "http.run_request");
            if ui::icon_button_enabled(ui, "run", active.is_some(), &tip).clicked() {
                self.run_at_caret(host);
            }
            if ui::icon_button_enabled(ui, "rerun", active.is_some(), tr!("http.run_all")).clicked()
            {
                self.run_all(host);
            }
            if let Some(path) = &active {
                let root = host.root().to_path_buf();
                self.environment_combo(ui, path, &root);
                let errors = self.envs.as_ref().map(|c| c.environments.errors.clone());
                for error in errors.unwrap_or_default() {
                    ui.colored_label(ui::theme(ui.ctx()).error, error);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let any = !self.history.is_empty();
                if ui::icon_button_enabled(ui, "delete", any, tr!("http.clear_history")).clicked() {
                    self.history
                        .retain(|e| matches!(e.outcome, Outcome::Running));
                    self.selected = None;
                }
                let done = self
                    .selected_exchange()
                    .is_some_and(|e| matches!(e.outcome, Outcome::Done(..)));
                if ui::icon_button_enabled(ui, "openNewTab", done, tr!("http.open_in_editor"))
                    .clicked()
                    && let Some(exchange) = self.selected_exchange()
                {
                    self.open_in_editor(exchange, host);
                }
                if ui::icon_button_enabled(ui, "copy", done, tr!("http.copy_body")).clicked()
                    && let Some(Exchange {
                        outcome: Outcome::Done(_, pretty),
                        ..
                    }) = self.selected_exchange()
                {
                    ui.ctx().copy_text(pretty.clone());
                }
            });
        });
    }

    fn selected_exchange(&self) -> Option<&Exchange> {
        let id = self.selected?;
        self.history.iter().find(|e| e.id == id)
    }

    fn history_ui(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        if self.history.is_empty() {
            ui.add_space(8.0);
            ui.label(RichText::new(tr!("http.no_history")).color(t.text_secondary));
            return;
        }
        let mut open: Option<(PathBuf, usize)> = None;
        egui::ScrollArea::vertical()
            .id_salt("http_history")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for exchange in self.history.iter().rev() {
                    let selected = self.selected == Some(exchange.id);
                    let (rect, response) = ui::row(ui, selected);
                    let (status, color) = status_of(exchange, &t);
                    let font = egui::FontId::proportional(13.0);
                    let x =
                        ui::paint_text(ui, rect, rect.left() + 8.0, &status, color, font.clone());
                    let x = ui::paint_text(
                        ui,
                        rect,
                        x + 8.0,
                        &exchange.method,
                        t.text_secondary,
                        font.clone(),
                    );
                    ui::paint_text(ui, rect, x + 6.0, &exchange.title, t.text, font);
                    let response = response.on_hover_text(format!(
                        "{} {}\n{}",
                        exchange.method,
                        exchange.url,
                        exchange.path.display()
                    ));
                    if response.clicked() {
                        self.selected = Some(exchange.id);
                    }
                    if response.double_clicked() {
                        open = Some((exchange.path.clone(), exchange.line));
                    }
                }
            });
        if let Some((path, line)) = open {
            host.open_at(path, line, 0, 0);
        }
    }

    fn response_ui(&mut self, ui: &mut egui::Ui) {
        let t = ui::theme(ui.ctx());
        let Some(index) = self
            .selected
            .and_then(|id| self.history.iter().position(|e| e.id == id))
        else {
            ui.add_space(8.0);
            let tip = crate::keymap::tip(tr!("http.run_request"), "http.run_request");
            ui.label(RichText::new(trf!("http.how_to_run", run = tip)).color(t.text_secondary));
            return;
        };
        let mut tab = self.tab;
        let exchange = &self.history[index];
        ui.horizontal(|ui| {
            let (status, color) = status_of(exchange, &t);
            ui.label(RichText::new(status).color(color).strong());
            if let Outcome::Done(response, _) = &exchange.outcome {
                ui.label(&response.reason);
                ui.label(RichText::new(send::human_time(response.elapsed)).color(t.text_secondary));
                let mut size = send::human_size(response.body.len() as u64);
                if response.truncated {
                    size.push('+');
                }
                ui.label(RichText::new(size).color(t.text_secondary));
                ui.label(RichText::new(&response.version).color(t.text_secondary));
            }
            ui.label(
                RichText::new(format!("{} {}", exchange.method, exchange.url))
                    .color(t.text_secondary),
            );
        });
        ui.horizontal(|ui| {
            for (value, label) in [
                (Tab::Body, tr!("http.body")),
                (Tab::Headers, tr!("http.headers")),
                (Tab::Request, tr!("http.request")),
            ] {
                if ui.selectable_label(tab == value, label).clicked() {
                    tab = value;
                }
            }
        });
        ui.separator();
        let text: String = match (&exchange.outcome, tab) {
            (Outcome::Running, Tab::Request) => exchange.request.clone(),
            (Outcome::Running, _) => tr!("http.running").into(),
            (Outcome::Failed(_), Tab::Request) if !exchange.request.is_empty() => {
                exchange.request.clone()
            }
            (Outcome::Failed(error), _) => {
                ui.colored_label(t.error, error);
                String::new()
            }
            (Outcome::Done(_, pretty), Tab::Body) => pretty.clone(),
            (Outcome::Done(response, _), Tab::Headers) => response
                .headers
                .iter()
                .map(|(name, value)| format!("{name}: {value}\n"))
                .collect(),
            (Outcome::Done(..), Tab::Request) => exchange.request.clone(),
        };
        self.tab = tab;
        if !text.is_empty() {
            egui::ScrollArea::both()
                .id_salt("http_response")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut shown = text.as_str();
                    ui.add(
                        egui::TextEdit::multiline(&mut shown)
                            .code_editor()
                            .desired_width(f32::INFINITY)
                            .frame(egui::Frame::NONE),
                    );
                });
        }
    }
}

/// `200`, `…` while it runs, `!` when it failed, and its color.
fn status_of(exchange: &Exchange, t: &ui::Theme) -> (String, Color32) {
    match &exchange.outcome {
        Outcome::Running => ("…".into(), t.text_secondary),
        Outcome::Failed(_) => ("!".into(), t.error),
        Outcome::Done(response, _) => {
            let color = match response.status {
                200..=299 => t.success,
                300..=399 => t.warning,
                _ => t.error,
            };
            (response.status.to_string(), color)
        }
    }
}

impl BuiltinPlugin for HttpPlugin {
    fn id(&self) -> &'static str {
        "http"
    }
    fn name(&self) -> &'static str {
        tr!("plugin.http.name")
    }
    fn description(&self) -> &'static str {
        tr!("plugin.http.summary")
    }
    fn icon(&self) -> &'static str {
        crate::plugins::builtin::card_icon("http")
    }
    fn languages(&self) -> &'static [&'static str] {
        &["http"]
    }
    fn extensions_dir(&self) -> Option<&'static str> {
        Some("http")
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.ctx = Some(ctx.clone());
        self.poll();
        if std::mem::take(&mut self.show) {
            host.show_tool_window(&TOOL_WINDOWS[0]);
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        // Only in an `.http` file, and not while a field is typed in: elsewhere Ctrl+Enter is
        // the editor's or the field's.
        if host.active_file().is_none_or(|p| !is_http(&p)) || typing(ctx) {
            return;
        }
        if crate::keymap::pressed(ctx, "http.run_request") {
            self.run_at_caret(host);
        }
    }

    fn file_saved(&mut self, path: &Path) {
        let name = path.file_name().and_then(|n| n.to_str());
        if matches!(name, Some(env::PUBLIC | env::PRIVATE)) {
            self.envs = None;
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let Some(path) = host.active_file().filter(|p| is_http(p)) else {
            return;
        };
        let root = host.root().to_path_buf();
        let dir = path.parent().unwrap_or(&root).to_path_buf();
        if self.environments(&dir, &root).all.is_empty() {
            return;
        }
        self.environment_combo(ui, &path, &root);
    }

    fn tool_window(&mut self, id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        if id != TOOL_WINDOWS[0].id {
            return;
        }
        ui.set_min_height(ui.available_height());
        self.toolbar_ui(ui, host);
        ui.separator();
        egui::Panel::left("http_history_panel")
            .resizable(true)
            .default_size(280.0)
            .show(ui, |ui| self.history_ui(ui, host));
        self.response_ui(ui);
    }

    fn commands(&self) -> Vec<Command> {
        vec![
            Command {
                id: "http.run",
                label: tr!("http.run_request").into(),
            },
            Command {
                id: "http.run_all",
                label: tr!("http.run_all").into(),
            },
            Command {
                id: "http.open",
                label: tr!("http.client").into(),
            },
        ]
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "http.run" => self.run_at_caret(host),
            "http.run_all" => self.run_all(host),
            "http.open" => host.show_tool_window(&TOOL_WINDOWS[0]),
            _ => {}
        }
    }

    fn gutter_commands(&self, path: &Path) -> Vec<Command> {
        if !is_http(path) {
            return Vec::new();
        }
        vec![
            Command {
                id: "http.run",
                label: tr!("http.run_request").into(),
            },
            Command {
                id: "http.run_all",
                label: tr!("http.run_all").into(),
            },
        ]
    }

    fn run_marks(&mut self, path: &Path, language: &str, text: &str) -> Vec<RunMark> {
        if language != "http" && !is_http(path) {
            return Vec::new();
        }
        let hash = hash(text);
        let same = self
            .parsed
            .as_ref()
            .is_some_and(|p| p.path == path && p.hash == hash);
        if !same {
            self.parsed = Some(Parsed {
                path: path.to_path_buf(),
                hash,
                file: parse::parse(text),
            });
        }
        let Some(parsed) = &self.parsed else {
            return Vec::new();
        };
        (parsed.file.requests.iter())
            .map(|request| {
                let state = (self.history.iter().rev())
                    .find(|e| e.path == path && e.line == request.line)
                    .map_or(RunState::New, Exchange::state);
                RunMark {
                    line: request.line,
                    label: trf!("http.run_named", name = request.title()),
                    state,
                }
            })
            .collect()
    }

    fn run_mark(&mut self, path: &Path, line: usize, host: &mut dyn Host) {
        if is_http(path) {
            self.run_line(path, line, host);
        }
    }
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/http/mod/tests.rs"]
mod tests;
