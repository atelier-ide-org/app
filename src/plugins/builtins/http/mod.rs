//! HTTP Client built-in plugin: runs the requests of `.http` and `.rest` files as the HTTP
//! Client of IntelliJ does. A run icon on each request line, Ctrl+Enter on the request under
//! the caret, the environments of `http-client.env.json`, and the responses in a tool window
//! with their history. The scripts of the requests run with Node.js (`script.rs`), and requests
//! go to and come from cURL (`curl.rs`).

pub mod curl;
pub mod env;
pub mod parse;
pub mod script;
pub mod send;

use crate::plugins::builtin::{BuiltinPlugin, Command, Dock, Host, RunMark, RunState, ToolWindow};
use crate::ui;
use eframe::egui::{self, Color32, RichText};
use parse::{HttpFile, Request, Variables};
use send::Response;
use std::collections::BTreeMap;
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
    /// What its scripts did, when it has some.
    script: Option<script::Report>,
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
    /// The tests and logs of its scripts.
    Tests,
}

struct EnvCache {
    dir: PathBuf,
    checked: Instant,
    environments: env::Environments,
}

/// What a thread sends back for a request: the request as it went, the response and its body to
/// read or what went wrong, what its scripts did and the global variables after them.
struct Answer {
    id: u64,
    sent: Option<(String, String)>,
    result: Result<(Response, String), String>,
    script: Option<script::Report>,
    globals: Option<BTreeMap<String, String>>,
}

/// The requests of a run, and what they need to be sent one after the other in a thread: the
/// variables of the environment and of the file, the globals of the scripts so far, the folder
/// of the file and the Node.js that runs the scripts.
struct Batch {
    requests: Vec<(u64, Request)>,
    environment: BTreeMap<String, String>,
    file: Vec<(String, String)>,
    globals: BTreeMap<String, String>,
    dir: PathBuf,
    node: Option<PathBuf>,
}

impl Batch {
    /// The variables of a request: the environment, the globals over it, the variables of the
    /// file over both.
    fn variables(&self, globals: &BTreeMap<String, String>) -> Variables {
        let mut values = self.environment.clone();
        values.extend(globals.iter().map(|(k, v)| (k.clone(), v.clone())));
        Variables::new(&values, &self.file)
    }

    /// Sends one request, with its scripts.
    fn send(&self, id: u64, request: &Request, globals: &mut BTreeMap<String, String>) -> Answer {
        let mut variables = self.variables(globals);
        let node = self.node.as_deref();
        let mut report: Option<script::Report> = None;
        if let Some(pre) = &request.pre_request {
            let done = script::run(node, pre, &self.dir, None, &variables.values, globals);
            variables.values.extend(done.variables.clone());
            *globals = done.globals.clone();
            report = Some(done);
        }
        let answer =
            |sent, result, report: Option<script::Report>, globals: &BTreeMap<_, _>| Answer {
                id,
                sent,
                result,
                globals: report.as_ref().map(|_| globals.clone()),
                script: report,
            };
        let prepared = match send::prepare(request, &variables, &self.dir) {
            Ok(prepared) => prepared,
            Err(error) => return answer(None, Err(error), report, globals),
        };
        let sent = Some((prepared.text(), prepared.url.clone()));
        let result = send::send(&prepared).map(|response| {
            let pretty = response.pretty_body();
            (response, pretty)
        });
        if let (Some(handler), Ok((response, _))) = (&request.handler, &result) {
            let done = script::run(
                node,
                handler,
                &self.dir,
                Some(response),
                &variables.values,
                globals,
            );
            *globals = done.globals.clone();
            report = Some(match report {
                Some(pre) => pre.then(done),
                None => done,
            });
        }
        answer(sent, result, report, globals)
    }
}

/// The cURL command being pasted (Import from cURL), and what was wrong with the last one.
#[derive(Default)]
struct Import {
    command: String,
    error: Option<String>,
}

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
    /// The variables the scripts kept with `client.global.set`, for the session.
    globals: BTreeMap<String, String>,
    import: Option<Import>,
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
            globals: BTreeMap::new(),
            import: None,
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
        let mut values = (self.envs.as_ref())
            .map(|cache| cache.environments.values(self.environment.as_deref()))
            .unwrap_or_default();
        values.extend(self.globals.clone());
        Variables::new(&values, &file.variables)
    }

    /// The values of the environment chosen for a file, without the globals.
    fn environment_values(&mut self, path: &Path, root: &Path) -> BTreeMap<String, String> {
        let dir = path.parent().unwrap_or(root).to_path_buf();
        self.environments(&dir, root);
        (self.envs.as_ref())
            .map(|cache| cache.environments.values(self.environment.as_deref()))
            .unwrap_or_default()
    }

    /// Sends requests of a file, one after the other, in a thread: the globals a script sets go
    /// to the next requests.
    fn run(&mut self, path: &Path, requests: Vec<Request>, file: &HttpFile, host: &mut dyn Host) {
        if requests.is_empty() {
            host.notify(tr!("http.no_request").into());
            return;
        }
        let root = host.root().to_path_buf();
        // What the requests look like with the variables known now, for the history while they
        // run: they are filled again before each goes, a script may change them.
        let variables = self.variables(path, file, &root);
        let dir = path.parent().unwrap_or(&root).to_path_buf();
        let scripts = requests
            .iter()
            .any(|r| r.pre_request.is_some() || r.handler.is_some());
        let mut batch = Batch {
            requests: Vec::new(),
            environment: self.environment_values(path, &root),
            file: file.variables.clone(),
            globals: self.globals.clone(),
            dir: dir.clone(),
            node: scripts.then(|| script::node(&root)).flatten(),
        };
        for request in requests {
            let id = self.next_id;
            self.next_id += 1;
            let prepared = send::prepare(&request, &variables, &dir).ok();
            self.history.push(Exchange {
                id,
                path: path.to_path_buf(),
                line: request.line,
                title: request.title(),
                method: request.method.clone(),
                url: prepared
                    .as_ref()
                    .map_or(request.url.clone(), |p| p.url.clone()),
                request: prepared.map(|p| p.text()).unwrap_or_default(),
                outcome: Outcome::Running,
                script: None,
            });
            self.selected = Some(id);
            batch.requests.push((id, request));
        }
        let extra = self.history.len().saturating_sub(HISTORY);
        self.history.drain(..extra);
        self.show = true;
        let sender = self.results.0.clone();
        let ctx = self.ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("http-client".into())
            .spawn(move || {
                let mut globals = batch.globals.clone();
                for (id, request) in &batch.requests {
                    let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        batch.send(*id, request, &mut globals)
                    }))
                    .unwrap_or_else(|_| Answer {
                        id: *id,
                        sent: None,
                        result: Err(tr!("http.failed").into()),
                        script: None,
                        globals: None,
                    });
                    if sender.send(answer).is_err() {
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
        while let Ok(answer) = self.results.1.try_recv() {
            if let Some(globals) = answer.globals {
                self.globals = globals;
            }
            if let Some(exchange) = self.history.iter_mut().find(|e| e.id == answer.id) {
                if let Some((request, url)) = answer.sent {
                    exchange.request = request;
                    exchange.url = url;
                }
                exchange.outcome = match answer.result {
                    Ok((response, pretty)) => Outcome::Done(Box::new(response), pretty),
                    Err(error) => Outcome::Failed(error),
                };
                exchange.script = answer.script;
            }
        }
    }

    /// The request under the caret of the active `.http` file, and its file.
    fn request_at_caret(&self, host: &dyn Host) -> Option<(PathBuf, HttpFile, Request)> {
        let path = host.active_file().filter(|p| is_http(p))?;
        let line = host
            .editor_state()
            .filter(|s| s.path.as_deref() == Some(path.as_path()))
            .map_or(0, |s| s.line.saturating_sub(1));
        let file = self.file_of(&path)?;
        let request = file.at_line(line)?.clone();
        Some((path, file, request))
    }

    /// Copy as cURL: the request under the caret, its variables filled when they are known.
    fn copy_as_curl(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some((path, file, request)) = self.request_at_caret(host) else {
            host.notify(tr!("http.open_http_file").into());
            return;
        };
        let root = host.root().to_path_buf();
        let variables = self.variables(&path, &file, &root);
        let dir = path.parent().unwrap_or(&root).to_path_buf();
        let command = match send::prepare(&request, &variables, &dir) {
            Ok(prepared) => {
                let body = prepared
                    .body
                    .as_ref()
                    .map(|b| String::from_utf8_lossy(b).into_owned());
                curl::to_curl(
                    &prepared.method,
                    &prepared.url,
                    &prepared.headers,
                    body.as_deref(),
                )
            }
            // Unknown variables: the request as written.
            Err(_) => {
                let body = match &request.body {
                    parse::Body::Text(text) => Some(text.clone()),
                    parse::Body::File { path, .. } => Some(format!("@{path}")),
                    parse::Body::None => None,
                };
                curl::to_curl(
                    &request.method,
                    &request.url,
                    &request.headers,
                    body.as_deref(),
                )
            }
        };
        ctx.copy_text(command);
        host.notify(tr!("http.curl_copied").into());
    }

    /// Import from cURL: the request a pasted command makes, inserted at the caret.
    fn import_window(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(import) = &mut self.import else {
            return;
        };
        let mut result = None;
        let title = tr!("http.import_curl");
        egui::Window::new(title)
            .id(egui::Id::unique("http_import_curl"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui::dialog_title(ui, title);
                ui.label(tr!("http.import_curl_hint"));
                ui.add(
                    egui::TextEdit::multiline(&mut import.command)
                        .code_editor()
                        .desired_rows(8)
                        .desired_width(520.0)
                        .hint_text("curl -X POST https://example.com -H 'Content-Type: application/json' -d '{}'"),
                );
                if let Some(error) = &import.error {
                    ui.colored_label(ui::theme(ui.ctx()).error, error);
                }
                let (ok, cancel) = ui::dialog_buttons(ui, tr!("http.import"));
                if ok {
                    result = Some(true);
                } else if cancel {
                    result = Some(false);
                }
            });
        match result {
            Some(true) => match curl::parse(&import.command) {
                Ok(request) => {
                    let mut text = curl::to_http(&request);
                    // On a line of its own, after what the caret follows.
                    let column = host.editor_state().map_or(1, |s| s.column);
                    if column > 1 {
                        text.insert(0, '\n');
                    }
                    host.insert_text(&text);
                    self.import = None;
                }
                Err(error) => import.error = Some(error),
            },
            Some(false) => self.import = None,
            None => {}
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
        if exchange.script.is_none() && tab == Tab::Tests {
            tab = Tab::Body;
        }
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
            if let Some(report) = &exchange.script {
                // The tab of the scripts says how their tests went.
                let (failed, all) = report.score();
                let label = match all {
                    0 => tr!("http.tests").to_string(),
                    _ => trf!("http.tests_score", passed = all - failed, all = all),
                };
                let color = match (failed, &report.error) {
                    (0, None) if all > 0 => t.success,
                    (0, None) => t.text,
                    _ => t.error,
                };
                let text = RichText::new(label).color(color);
                if ui.selectable_label(tab == Tab::Tests, text).clicked() {
                    tab = Tab::Tests;
                }
            }
        });
        ui.separator();
        let text: String = match (&exchange.outcome, tab) {
            (_, Tab::Tests) => exchange
                .script
                .as_ref()
                .map(script::Report::text)
                .unwrap_or_default(),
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

    fn windows(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.import_window(ctx, host);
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
            Command {
                id: "http.import_curl",
                label: tr!("http.import_curl").into(),
            },
            Command {
                id: "http.copy_curl",
                label: tr!("http.copy_curl").into(),
            },
        ]
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "http.run" => self.run_at_caret(host),
            "http.run_all" => self.run_all(host),
            "http.open" => host.show_tool_window(&TOOL_WINDOWS[0]),
            "http.import_curl" => match host.active_file().filter(|p| is_http(p)) {
                Some(_) => self.import = Some(Import::default()),
                None => host.notify(tr!("http.open_http_file").into()),
            },
            "http.copy_curl" => {
                if let Some(ctx) = self.ctx.clone() {
                    self.copy_as_curl(&ctx, host);
                }
            }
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
            Command {
                id: "http.import_curl",
                label: tr!("http.import_curl").into(),
            },
            Command {
                id: "http.copy_curl",
                label: tr!("http.copy_curl").into(),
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
