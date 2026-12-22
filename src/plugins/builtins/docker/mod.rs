//! Docker built-in plugin: the containers, images, volumes and networks of the local daemon, and
//! the Compose files of the project, with the installed `docker` command, as IntelliJ's Docker
//! service. Containers are started, stopped, removed, followed in their logs and opened in a
//! shell; images run, pulled and removed; a Dockerfile builds from its gutter.

pub mod cli;

use crate::plugins::builtin::{BuiltinPlugin, Command, Dock, Host, RunMark, RunState, ToolWindow};
use crate::ui;
use anyhow::{Result, anyhow};
use cli::{
    ComposeService, Container, ContainerAction, Image, Kind, Network, RunOptions, Unavailable,
    Volume,
};
use eframe::egui::{self, Color32, RichText};
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "docker.view",
    title: crate::i18n::Text("docker.docker"),
    icon: "docker/icon",
    dock: Dock::Bottom,
    // As in IntelliJ, Docker has no shortcut: it is a group of the Services window (Alt+8).
    shortcut: "",
}];

/// The syntax of Dockerfiles, which syntect does not have.
pub const DOCKERFILE_SYNTAX: &str = include_str!("dockerfile.sublime-syntax");

const REFRESH_EVERY: Duration = Duration::from_secs(5);
/// Without `docker`, or without its daemon, it is asked again this rarely.
const RETRY_EVERY: Duration = Duration::from_secs(30);
/// The window is considered closed when it was not drawn for this long.
const VISIBLE_FOR: Duration = Duration::from_millis(1500);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Containers,
    Images,
    Volumes,
    Networks,
    Compose,
}

impl Tab {
    const ALL: [Tab; 5] = [
        Tab::Containers,
        Tab::Images,
        Tab::Volumes,
        Tab::Networks,
        Tab::Compose,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::Containers => tr!("docker.containers"),
            Tab::Images => tr!("docker.images"),
            Tab::Volumes => tr!("docker.volumes"),
            Tab::Networks => tr!("docker.networks"),
            Tab::Compose => "Compose",
        }
    }
}

/// What one refresh reads.
#[derive(Default)]
struct Lists {
    containers: Vec<Container>,
    /// None: not asked (only the containers are, for the Services window).
    images: Option<Vec<Image>>,
    volumes: Option<Vec<Volume>>,
    networks: Option<Vec<Network>>,
    compose_files: Vec<PathBuf>,
}

struct Detail {
    title: String,
    text: String,
    error: bool,
}

/// A destructive action, asked first.
struct Confirm {
    title: String,
    text: String,
    label: String,
    args: Vec<String>,
}

struct Task<T> {
    handle: JoinHandle<Result<T>>,
}

impl<T: Send + 'static> Task<T> {
    fn spawn(f: impl FnOnce() -> Result<T> + Send + 'static) -> Self {
        Self {
            handle: thread::spawn(f),
        }
    }

    fn poll(task: &mut Option<Self>) -> Option<Result<T>> {
        if task.as_ref().is_some_and(|t| t.handle.is_finished()) {
            let t = task.take()?;
            return Some(
                t.handle
                    .join()
                    .unwrap_or_else(|_| Err(anyhow!(tr!("docker.command_crashed")))),
            );
        }
        None
    }
}

#[derive(Default)]
pub struct DockerPlugin {
    root: PathBuf,
    tab: Tab,
    filter: String,
    containers: Vec<Container>,
    images: Vec<Image>,
    volumes: Vec<Volume>,
    networks: Vec<Network>,
    compose_files: Vec<PathBuf>,
    compose: usize,
    compose_services: Vec<ComposeService>,
    compose_error: Option<String>,
    /// Why `docker` does not answer, when it does not.
    unavailable: Option<Unavailable>,
    loaded: bool,
    /// The key of the selected row of the tab: an id, or a name.
    selected: Option<String>,
    detail: Option<Detail>,
    detail_job: Option<(String, Task<String>)>,
    confirm: Option<Confirm>,
    run_dialog: Option<RunOptions>,
    pull: String,
    list_job: Option<Task<Lists>>,
    compose_job: Option<(PathBuf, Task<Vec<ComposeService>>)>,
    action_job: Option<(String, Task<String>)>,
    refreshed_at: Option<Instant>,
    compose_at: Option<Instant>,
    drawn_at: Option<Instant>,
    /// When the Services window last asked for the containers.
    services_asked: Cell<Option<Instant>>,
    stale: bool,
    /// The run icons of the gutter of the last document asked: its path, and each line with
    /// the service it starts (none: all of them, or the build of a Dockerfile).
    marks: Option<(PathBuf, Vec<ServiceMark>)>,
}

/// A run icon of the gutter: its line, and the service it starts (none: all of them, or the
/// build of a Dockerfile).
type ServiceMark = (usize, Option<String>);

/// A row of a table: its key, and each cell with its color.
type Row = (String, Vec<(String, Option<Color32>)>);

impl DockerPlugin {
    fn visible(&self) -> bool {
        self.drawn_at.is_some_and(|t| t.elapsed() < VISIBLE_FOR)
    }

    fn wanted(&self) -> bool {
        self.visible()
            || self
                .services_asked
                .get()
                .is_some_and(|t| t.elapsed() < VISIBLE_FOR)
    }

    fn reload(&mut self) {
        self.stale = true;
    }

    fn load(&mut self) {
        let full = self.visible();
        let root = self.root.clone();
        self.stale = false;
        self.refreshed_at = Some(Instant::now());
        self.list_job = Some(Task::spawn(move || {
            let containers = cli::parse_lines(&cli::docker(&cli::list_args(Kind::Containers))?);
            let mut lists = Lists {
                containers,
                ..Lists::default()
            };
            if full {
                lists.images = Some(cli::parse_lines(&cli::docker(&cli::list_args(
                    Kind::Images,
                ))?));
                lists.volumes = Some(cli::parse_lines(&cli::docker(&cli::list_args(
                    Kind::Volumes,
                ))?));
                lists.networks = Some(cli::parse_lines(&cli::docker(&cli::list_args(
                    Kind::Networks,
                ))?));
                lists.compose_files = cli::find_compose_files(&root);
            }
            Ok(lists)
        }));
    }

    fn compose_file(&self) -> Option<PathBuf> {
        self.compose_files.get(self.compose).cloned()
    }

    fn load_compose(&mut self) {
        let Some(file) = self.compose_file() else {
            return;
        };
        self.compose_at = Some(Instant::now());
        let args = cli::compose_ps_args(&file);
        let dir = file.parent().map(Path::to_path_buf);
        self.compose_job = Some((
            file,
            Task::spawn(move || Ok(cli::parse_lines(&cli::docker_in(&args, dir.as_deref())?))),
        ));
    }

    /// Runs `docker` in the background; the lists are read again once it is done.
    fn run_action(&mut self, label: String, args: Vec<String>) {
        if self.action_job.is_some() {
            return;
        }
        self.action_job = Some((label, Task::spawn(move || cli::docker(&args))));
    }

    fn show(&mut self, title: String, args: Vec<String>) {
        self.detail = Some(Detail {
            title: title.clone(),
            text: tr!("docker.loading").into(),
            error: false,
        });
        self.detail_job = Some((title, Task::spawn(move || cli::docker(&args))));
    }

    /// A command of `docker` typed in a terminal of its own (logs, shell, build, compose up), in
    /// `dir` of the project.
    fn in_terminal(&self, host: &mut dyn Host, name: String, dir: &Path, args: &[String]) {
        let root = host.root().to_path_buf();
        let command = crate::plugins::command_in(dir, &root, "docker", args);
        host.run_configuration(name, command);
    }

    fn compose_up(&self, host: &mut dyn Host, file: &Path, service: Option<&str>) {
        let dir = file.parent().unwrap_or(file);
        let name = match service {
            Some(service) => format!("compose up {service}"),
            None => "compose up".into(),
        };
        self.in_terminal(host, name, dir, &cli::compose_up_args(file, service));
    }

    fn ask_compose_down(&mut self, file: &Path) {
        let shown = self.relative(file);
        self.confirm = Some(Confirm {
            title: tr!("docker.compose_down").into(),
            text: trf!("docker.compose_down_confirm", file = shown),
            label: format!("compose down {shown}"),
            args: cli::compose_down_args(file),
        });
    }

    fn build(&self, host: &mut dyn Host, dockerfile: &Path) {
        let dir = dockerfile.parent().unwrap_or(dockerfile);
        let tag = cli::image_tag(dockerfile);
        let args = cli::build_args(dockerfile, &tag);
        self.in_terminal(host, format!("docker build {tag}"), dir, &args);
    }

    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }

    fn poll(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        if host.root() != self.root {
            self.root = host.root().to_path_buf();
            self.compose_files.clear();
            self.compose_services.clear();
            self.compose = 0;
            self.reload();
        }
        if let Some(result) = Task::poll(&mut self.list_job) {
            self.loaded = true;
            match result {
                Ok(lists) => {
                    self.unavailable = None;
                    self.containers = lists.containers;
                    if let Some(images) = lists.images {
                        self.images = images;
                    }
                    if let Some(volumes) = lists.volumes {
                        self.volumes = volumes;
                    }
                    if let Some(networks) = lists.networks {
                        self.networks = networks;
                    }
                    if self.visible() && lists.compose_files != self.compose_files {
                        self.compose_files = lists.compose_files;
                        self.compose = self.compose.min(self.compose_files.len().saturating_sub(1));
                        self.compose_services.clear();
                        self.compose_at = None;
                    }
                }
                Err(e) => {
                    self.unavailable = Some(match cli::unavailable(&e) {
                        Some(reason) => reason.clone(),
                        None => Unavailable::Failed(format!("{e:#}")),
                    });
                    self.containers.clear();
                    self.images.clear();
                    self.volumes.clear();
                    self.networks.clear();
                }
            }
        }
        if let Some((file, task)) = self.compose_job.take() {
            let mut slot = Some(task);
            match Task::poll(&mut slot) {
                Some(result) if Some(&file) == self.compose_file().as_ref() => match result {
                    Ok(services) => {
                        self.compose_services = services;
                        self.compose_error = None;
                    }
                    Err(e) => {
                        self.compose_services.clear();
                        self.compose_error = Some(format!("{e:#}"));
                    }
                },
                Some(_) => {}
                None => self.compose_job = slot.map(|t| (file, t)),
            }
        }
        if let Some((title, task)) = self.detail_job.take() {
            let mut slot = Some(task);
            match Task::poll(&mut slot) {
                Some(result) => {
                    if self.detail.as_ref().is_some_and(|d| d.title == title) {
                        let (text, error) = match result {
                            Ok(text) => (text, false),
                            Err(e) => (format!("{e:#}"), true),
                        };
                        self.detail = Some(Detail { title, text, error });
                    }
                }
                None => self.detail_job = slot.map(|t| (title, t)),
            }
        }
        if let Some((label, task)) = self.action_job.take() {
            let mut slot = Some(task);
            match Task::poll(&mut slot) {
                Some(Ok(_)) => {
                    host.balloon("Docker", trf!("docker.done", label = label), false);
                    self.reload();
                    self.compose_at = None;
                }
                Some(Err(e)) => {
                    host.balloon(
                        &trf!("docker.failed", label = label),
                        format!("{e:#}"),
                        true,
                    );
                    self.reload();
                }
                None => self.action_job = slot.map(|t| (label, t)),
            }
        }
        if self.wanted() && self.list_job.is_none() {
            let every = match self.unavailable {
                Some(Unavailable::Missing | Unavailable::DaemonDown(_)) => RETRY_EVERY,
                _ => REFRESH_EVERY,
            };
            if self.refreshed_at.is_none_or(|t| t.elapsed() > every) {
                self.stale = true;
            }
            if self.stale {
                self.load();
            }
        }
        if self.visible()
            && self.tab == Tab::Compose
            && self.unavailable.is_none()
            && self.compose_job.is_none()
            && self.compose_at.is_none_or(|t| t.elapsed() > REFRESH_EVERY)
        {
            self.load_compose();
        }
        let busy = self.list_job.is_some()
            || self.compose_job.is_some()
            || self.detail_job.is_some()
            || self.action_job.is_some();
        if busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        } else if self.wanted() {
            ctx.request_repaint_after(REFRESH_EVERY);
        }
    }

    // ---- Interface ---------------------------------------------------------------------------

    fn toolbar_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            for tab in Tab::ALL {
                if ui.selectable_label(self.tab == tab, tab.label()).clicked() && self.tab != tab {
                    self.tab = tab;
                    self.selected = None;
                    self.reload();
                }
            }
            ui.separator();
            ui::search_field(ui, &mut self.filter, tr!("docker.filter"), 160.0);
            if ui::icon_button(ui, "refresh", tr!("docker.refresh")).clicked() {
                self.reload();
                self.compose_at = None;
            }
            if self.list_job.is_some() || self.action_job.is_some() {
                ui.spinner();
            }
        });
    }

    fn unavailable_ui(&mut self, ui: &mut egui::Ui, reason: &Unavailable) {
        let t = ui::theme(ui.ctx());
        ui.add_space(8.0);
        match reason {
            Unavailable::Missing => {
                ui.label(RichText::new(tr!("docker.not_found")).strong());
                ui.hyperlink_to(tr!("docker.install"), cli::INSTALL_URL);
            }
            Unavailable::DaemonDown(details) => {
                ui.label(RichText::new(tr!("docker.daemon_down")).strong());
                ui.label(RichText::new(details).color(t.text_secondary));
            }
            Unavailable::Failed(details) => {
                ui.label(RichText::new(details).color(t.deleted));
            }
        }
        ui.add_space(6.0);
        if ui::button(ui, tr!("docker.retry")).clicked() {
            self.reload();
        }
    }

    fn matches(&self, cells: &[&str]) -> bool {
        let filter = self.filter.to_lowercase();
        filter.is_empty() || cells.iter().any(|c| c.to_lowercase().contains(&filter))
    }

    /// A table: headers, then rows of a key and cells; the first cell is the one to select.
    fn table_ui(&mut self, ui: &mut egui::Ui, id: &str, headers: &[&str], rows: Vec<Row>) {
        let t = ui::theme(ui.ctx());
        if rows.is_empty() {
            let text = if self.loaded {
                tr!("docker.nothing")
            } else {
                tr!("docker.loading")
            };
            ui.label(RichText::new(text).color(t.text_secondary));
            return;
        }
        let mut clicked = None;
        egui::ScrollArea::both()
            .id_salt(id)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new(id)
                    .striped(true)
                    .num_columns(headers.len())
                    .spacing([18.0, 4.0])
                    .show(ui, |ui| {
                        for header in headers {
                            ui.label(
                                RichText::new(*header)
                                    .font(ui::semibold(12.0))
                                    .color(t.text_secondary),
                            );
                        }
                        ui.end_row();
                        for (key, cells) in &rows {
                            for (c, (cell, color)) in cells.iter().enumerate() {
                                if c == 0 {
                                    let on = self.selected.as_ref() == Some(key);
                                    if ui.selectable_label(on, cell).clicked() {
                                        clicked = Some(key.clone());
                                    }
                                } else {
                                    let mut text = RichText::new(cell);
                                    if let Some(color) = color {
                                        text = text.color(*color);
                                    }
                                    ui.label(text);
                                }
                            }
                            ui.end_row();
                        }
                    });
            });
        if let Some(key) = clicked {
            self.selected = Some(key);
        }
    }

    fn containers_ui(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        let selected = self
            .selected
            .as_ref()
            .and_then(|id| self.containers.iter().find(|c| &c.id == id))
            .cloned();
        if let Some(c) = selected {
            let name = c.name().to_string();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(RichText::new(&name).strong());
                ui.add_space(6.0);
                let running = c.running();
                if ui::icon_button_enabled(ui, "run", !running, tr!("docker.start")).clicked() {
                    self.run_action(
                        trf!("docker.starting", name = name),
                        cli::container_args(ContainerAction::Start, &c.id),
                    );
                }
                if ui::icon_button_enabled(ui, "stop", running, tr!("docker.stop")).clicked() {
                    self.run_action(
                        trf!("docker.stopping", name = name),
                        cli::container_args(ContainerAction::Stop, &c.id),
                    );
                }
                if ui::icon_button(ui, "rerun", tr!("docker.restart")).clicked() {
                    self.run_action(
                        trf!("docker.restarting", name = name),
                        cli::container_args(ContainerAction::Restart, &c.id),
                    );
                }
                if ui::icon_button(ui, "show", tr!("docker.logs")).clicked() {
                    let root = self.root.clone();
                    self.in_terminal(host, format!("logs {name}"), &root, &cli::logs_args(&c.id));
                }
                if ui::icon_button_enabled(ui, "terminal", running, tr!("docker.shell")).clicked() {
                    let root = host.root().to_path_buf();
                    let command =
                        crate::plugins::command_in(&root, &root, "docker", &cli::shell_args(&c.id));
                    host.run_in_new_terminal(command);
                }
                if ui::icon_button(ui, "structure", tr!("docker.inspect")).clicked() {
                    self.show(format!("inspect {name}"), cli::inspect_args(&c.id));
                }
                if ui::icon_button(ui, "delete", tr!("docker.remove")).clicked() {
                    self.confirm = Some(Confirm {
                        title: tr!("docker.remove_container").into(),
                        text: trf!("docker.remove_container_confirm", name = name),
                        label: trf!("docker.removing", name = name),
                        args: cli::container_args(ContainerAction::Remove, &c.id),
                    });
                }
            });
        }
        let rows = (self.containers.iter())
            .filter(|c| self.matches(&[c.name(), &c.image, &c.status, &c.ports]))
            .map(|c| {
                let color = match c.state.as_str() {
                    "running" => Some(t.added),
                    "paused" | "restarting" | "created" => Some(t.modified),
                    "dead" => Some(t.deleted),
                    _ if c.status.starts_with("Exited (0)") => Some(t.text_secondary),
                    _ => Some(t.deleted),
                };
                let cells = vec![
                    (c.name().to_string(), None),
                    (c.image.clone(), None),
                    (c.status.clone(), color),
                    (c.ports.clone(), None),
                    (c.compose_project().unwrap_or_default().to_string(), None),
                ];
                (c.id.clone(), cells)
            })
            .collect();
        let headers = [
            tr!("docker.name"),
            "Image",
            tr!("docker.status"),
            "Ports",
            "Compose",
        ];
        self.table_ui(ui, "docker_containers", &headers, rows);
    }

    fn images_ui(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.pull)
                    .hint_text(tr!("docker.image_to_pull"))
                    .desired_width(220.0),
            );
            let enter = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let name = self.pull.trim().to_string();
            if (ui::button(ui, tr!("docker.pull")).clicked() || enter) && !name.is_empty() {
                self.run_action(trf!("docker.pulling", name = name), cli::pull_args(&name));
                self.pull.clear();
            }
        });
        let selected = self
            .selected
            .as_ref()
            .and_then(|id| self.images.iter().find(|i| &i.id == id))
            .cloned();
        if let Some(image) = selected {
            let reference = image.reference();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(RichText::new(&reference).strong());
                ui.add_space(6.0);
                if ui::icon_button(ui, "run", tr!("docker.run_image")).clicked() {
                    self.run_dialog = Some(RunOptions {
                        image: reference.clone(),
                        ..RunOptions::default()
                    });
                }
                if ui::icon_button(ui, "structure", tr!("docker.inspect")).clicked() {
                    self.show(format!("inspect {reference}"), cli::inspect_args(&image.id));
                }
                if ui::icon_button(ui, "delete", tr!("docker.remove")).clicked() {
                    // By name, so that an image of several tags loses this one only.
                    let target = match image.repository.as_str() {
                        "<none>" | "" => image.id.clone(),
                        _ => reference.clone(),
                    };
                    self.confirm = Some(Confirm {
                        title: tr!("docker.remove_image").into(),
                        text: trf!("docker.remove_image_confirm", name = reference),
                        label: trf!("docker.removing", name = reference),
                        args: cli::remove_image_args(&target),
                    });
                }
            });
        }
        let rows = (self.images.iter())
            .filter(|i| self.matches(&[&i.repository, &i.tag, &i.id]))
            .map(|i| {
                let cells = vec![
                    (i.repository.clone(), None),
                    (i.tag.clone(), None),
                    (cli::short_id(&i.id).to_string(), None),
                    (i.created.clone(), None),
                    (i.size.clone(), None),
                ];
                (i.id.clone(), cells)
            })
            .collect();
        let headers = [
            tr!("docker.repository"),
            "Tag",
            "ID",
            tr!("docker.created"),
            tr!("docker.size"),
        ];
        self.table_ui(ui, "docker_images", &headers, rows);
    }

    fn volumes_ui(&mut self, ui: &mut egui::Ui) {
        if let Some(name) = self.selected.clone()
            && self.volumes.iter().any(|v| v.name == name)
        {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(RichText::new(&name).strong());
                ui.add_space(6.0);
                if ui::icon_button(ui, "structure", tr!("docker.inspect")).clicked() {
                    self.show(
                        format!("inspect {name}"),
                        cli::strings(&["volume", "inspect", &name]),
                    );
                }
                if ui::icon_button(ui, "delete", tr!("docker.remove")).clicked() {
                    self.confirm = Some(Confirm {
                        title: tr!("docker.remove_volume").into(),
                        text: trf!("docker.remove_volume_confirm", name = name),
                        label: trf!("docker.removing", name = name),
                        args: cli::remove_volume_args(&name),
                    });
                }
            });
        }
        let rows = (self.volumes.iter())
            .filter(|v| self.matches(&[&v.name, &v.driver]))
            .map(|v| {
                let cells = vec![
                    (v.name.clone(), None),
                    (v.driver.clone(), None),
                    (v.mountpoint.clone(), None),
                ];
                (v.name.clone(), cells)
            })
            .collect();
        let headers = [tr!("docker.name"), "Driver", "Mountpoint"];
        self.table_ui(ui, "docker_volumes", &headers, rows);
    }

    fn networks_ui(&mut self, ui: &mut egui::Ui) {
        let selected = self
            .selected
            .as_ref()
            .and_then(|id| self.networks.iter().find(|n| &n.id == id))
            .cloned();
        if let Some(network) = selected {
            let name = network.name.clone();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(RichText::new(&name).strong());
                ui.add_space(6.0);
                if ui::icon_button(ui, "structure", tr!("docker.inspect")).clicked() {
                    self.show(
                        format!("inspect {name}"),
                        cli::strings(&["network", "inspect", &network.id]),
                    );
                }
                let can_remove = !network.builtin();
                if ui::icon_button_enabled(ui, "delete", can_remove, tr!("docker.remove")).clicked()
                {
                    self.confirm = Some(Confirm {
                        title: tr!("docker.remove_network").into(),
                        text: trf!("docker.remove_network_confirm", name = name),
                        label: trf!("docker.removing", name = name),
                        args: cli::remove_network_args(&network.id),
                    });
                }
            });
        }
        let rows = (self.networks.iter())
            .filter(|n| self.matches(&[&n.name, &n.driver]))
            .map(|n| {
                let cells = vec![
                    (n.name.clone(), None),
                    (n.driver.clone(), None),
                    (n.scope.clone(), None),
                    (cli::short_id(&n.id).to_string(), None),
                ];
                (n.id.clone(), cells)
            })
            .collect();
        let headers = [tr!("docker.name"), "Driver", "Scope", "ID"];
        self.table_ui(ui, "docker_networks", &headers, rows);
    }

    fn compose_ui(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        if self.compose_files.is_empty() {
            let text = if self.loaded {
                tr!("docker.no_compose_file")
            } else {
                tr!("docker.loading")
            };
            ui.label(RichText::new(text).color(t.text_secondary));
            return;
        }
        let Some(file) = self.compose_file() else {
            return;
        };
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let shown = self.relative(&file);
            egui::ComboBox::from_id_salt("docker_compose_file")
                .selected_text(shown)
                .width(220.0)
                .show_ui(ui, |ui| {
                    for (i, path) in self.compose_files.clone().iter().enumerate() {
                        if ui
                            .selectable_label(self.compose == i, self.relative(path))
                            .clicked()
                            && self.compose != i
                        {
                            self.compose = i;
                            self.compose_services.clear();
                            self.compose_at = None;
                            self.selected = None;
                        }
                    }
                });
            if ui::icon_button(ui, "run", tr!("docker.compose_up")).clicked() {
                self.compose_up(host, &file, None);
            }
            if ui::icon_button(ui, "stop", tr!("docker.compose_down")).clicked() {
                self.ask_compose_down(&file);
            }
            if ui::icon_button(ui, "openNewTab", tr!("docker.open_file")).clicked() {
                host.open_file(file.clone());
            }
            if self.compose_job.is_some() {
                ui.spinner();
            }
        });
        if let Some(service) = self.selected.clone()
            && self.compose_services.iter().any(|s| s.service == service)
        {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.label(RichText::new(&service).strong());
                ui.add_space(6.0);
                if ui::icon_button(ui, "run", tr!("docker.run_service")).clicked() {
                    self.compose_up(host, &file, Some(&service));
                }
                if ui::icon_button(ui, "show", tr!("docker.logs")).clicked() {
                    let dir = file.parent().unwrap_or(&file).to_path_buf();
                    let args = cli::compose_args(&file, &["logs", "--follow", &service]);
                    self.in_terminal(host, format!("logs {service}"), &dir, &args);
                }
            });
        }
        if let Some(error) = &self.compose_error {
            ui.label(RichText::new(error).color(t.deleted));
            return;
        }
        let rows = (self.compose_services.iter())
            .filter(|s| self.matches(&[&s.service, &s.name, &s.image]))
            .map(|s| {
                let color = match s.state.as_str() {
                    "running" => Some(t.added),
                    "exited" | "dead" => Some(t.deleted),
                    _ => Some(t.modified),
                };
                let cells = vec![
                    (s.service.clone(), None),
                    (s.name.clone(), None),
                    (s.image.clone(), None),
                    (s.status.clone(), color),
                ];
                (s.service.clone(), cells)
            })
            .collect();
        let headers = [
            "Service",
            tr!("docker.container"),
            "Image",
            tr!("docker.status"),
        ];
        self.table_ui(ui, "docker_compose", &headers, rows);
    }

    fn detail_ui(&mut self, ui: &mut egui::Ui) {
        let t = ui::theme(ui.ctx());
        let Some(detail) = &mut self.detail else {
            return;
        };
        let mut close = false;
        ui.horizontal(|ui| {
            ui::section(ui, &detail.title);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::icon_button(ui, "close", tr!("docker.close")).clicked() {
                    close = true;
                }
                if ui::icon_button(ui, "copy", tr!("docker.copy")).clicked() {
                    ui.ctx().copy_text(detail.text.clone());
                }
            });
        });
        let color = if detail.error {
            t.deleted
        } else {
            ui.visuals().text_color()
        };
        egui::ScrollArea::both()
            .id_salt("docker_detail")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // Read only: a `&str` cannot be edited, only selected and copied.
                ui.add(
                    egui::TextEdit::multiline(&mut detail.text.as_str())
                        .font(egui::TextStyle::Monospace)
                        .text_color(color)
                        .desired_width(f32::INFINITY)
                        .frame(egui::Frame::NONE),
                )
                .on_hover_cursor(egui::CursorIcon::Text);
            });
        if close {
            self.detail = None;
            self.detail_job = None;
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(confirm) = &self.confirm else {
            return;
        };
        let mut result = None;
        egui::Window::new(&confirm.title)
            .id(egui::Id::unique("docker_confirm"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui::dialog_title(ui, &confirm.title);
                ui.label(&confirm.text);
                let (ok, cancel) = ui::dialog_buttons(ui, &confirm.title);
                if ok {
                    result = Some(true);
                } else if cancel {
                    result = Some(false);
                }
            });
        if let Some(ok) = result
            && let Some(confirm) = self.confirm.take()
            && ok
        {
            self.selected = None;
            self.run_action(confirm.label, confirm.args);
        }
    }

    fn run_window(&mut self, ctx: &egui::Context) {
        let Some(options) = &mut self.run_dialog else {
            return;
        };
        let mut result = None;
        let title = trf!("docker.run_title", image = options.image);
        egui::Window::new(&title)
            .id(egui::Id::unique("docker_run"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui::dialog_title(ui, &title);
                egui::Grid::new("docker_run_fields")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label(tr!("docker.container_name"));
                        ui.add(
                            egui::TextEdit::singleline(&mut options.name)
                                .hint_text(tr!("docker.optional"))
                                .desired_width(260.0),
                        );
                        ui.end_row();
                        ui.label("Ports");
                        ui.add(
                            egui::TextEdit::singleline(&mut options.ports)
                                .hint_text("8080:80, 5432:5432")
                                .desired_width(260.0),
                        );
                        ui.end_row();
                        ui.label(tr!("docker.environment"));
                        ui.add(
                            egui::TextEdit::singleline(&mut options.env)
                                .hint_text("KEY=value, OTHER=1")
                                .desired_width(260.0),
                        );
                        ui.end_row();
                    });
                let (ok, cancel) = ui::dialog_buttons(ui, tr!("docker.run"));
                if ok {
                    result = Some(true);
                } else if cancel {
                    result = Some(false);
                }
            });
        if let Some(ok) = result
            && let Some(options) = self.run_dialog.take()
            && ok
        {
            self.run_action(
                trf!("docker.running", name = options.image),
                cli::run_args(&options),
            );
            self.tab = Tab::Containers;
            self.selected = None;
        }
    }
}

impl BuiltinPlugin for DockerPlugin {
    fn id(&self) -> &'static str {
        "docker"
    }
    fn name(&self) -> &'static str {
        tr!("plugin.docker.name")
    }
    fn description(&self) -> &'static str {
        tr!("plugin.docker.summary")
    }
    fn icon(&self) -> &'static str {
        crate::plugins::builtin::card_icon("docker")
    }
    fn languages(&self) -> &'static [&'static str] {
        &["dockerfile"]
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.poll(ctx, host);
    }

    fn services(&self) -> Vec<crate::features::services::Item> {
        use crate::features::services::{Item, State};
        self.services_asked.set(Some(Instant::now()));
        let item = |label: String, state: State| Item {
            group: tr!("docker.docker"),
            icon: "docker/icon",
            label,
            state,
            run: None,
            tool: Some(&TOOL_WINDOWS[0]),
        };
        match &self.unavailable {
            Some(Unavailable::Missing) => vec![item(tr!("docker.not_found").into(), State::Idle)],
            Some(Unavailable::DaemonDown(_)) => {
                vec![item(tr!("docker.daemon_down").into(), State::Idle)]
            }
            _ => (self.containers.iter())
                .map(|c| {
                    let state = match c.state.as_str() {
                        "running" | "restarting" => State::Running,
                        "paused" => State::Paused,
                        "exited" | "dead" => State::Stopped,
                        _ => State::Idle,
                    };
                    item(c.name().to_string(), state)
                })
                .collect(),
        }
    }

    fn tool_window(&mut self, id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        if id != TOOL_WINDOWS[0].id {
            return;
        }
        self.drawn_at = Some(Instant::now());
        ui.set_min_height(ui.available_height());
        self.toolbar_ui(ui);
        ui.separator();
        if let Some(reason) = self.unavailable.clone() {
            self.unavailable_ui(ui, &reason);
            return;
        }
        if self.detail.is_some() {
            egui::Panel::right("docker_detail")
                .resizable(true)
                .default_size(ui.available_width() * 0.45)
                .show(ui, |ui| self.detail_ui(ui));
        }
        match self.tab {
            Tab::Containers => self.containers_ui(ui, host),
            Tab::Images => self.images_ui(ui),
            Tab::Volumes => self.volumes_ui(ui),
            Tab::Networks => self.networks_ui(ui),
            Tab::Compose => self.compose_ui(ui, host),
        }
    }

    fn windows(&mut self, ctx: &egui::Context, _host: &mut dyn Host) {
        self.confirm_window(ctx);
        self.run_window(ctx);
    }

    fn commands(&self) -> Vec<Command> {
        vec![
            Command {
                id: "docker.open",
                label: tr!("docker.command_open").into(),
            },
            Command {
                id: "docker.refresh",
                label: tr!("docker.command_refresh").into(),
            },
        ]
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "docker.open" => host.show_tool_window(&TOOL_WINDOWS[0]),
            "docker.refresh" => {
                self.reload();
                self.compose_at = None;
                host.show_tool_window(&TOOL_WINDOWS[0]);
            }
            _ => {}
        }
    }

    fn run_marks(&mut self, path: &Path, _language: &str, text: &str) -> Vec<RunMark> {
        let lines: Vec<(usize, Option<String>)> = if cli::is_compose_file(path) {
            cli::compose_service_lines(text)
        } else if cli::is_dockerfile(path) {
            cli::first_from_line(text)
                .map(|line| vec![(line, None)])
                .unwrap_or_default()
        } else {
            self.marks = None;
            return Vec::new();
        };
        let dockerfile = cli::is_dockerfile(path);
        let marks = (lines.iter())
            .map(|(line, service)| RunMark {
                line: *line,
                label: match (dockerfile, service) {
                    (true, _) => trf!("docker.build_image", tag = cli::image_tag(path)),
                    (false, Some(service)) => trf!("docker.run_service_named", service = service),
                    (false, None) => tr!("docker.compose_up").into(),
                },
                state: RunState::New,
            })
            .collect();
        self.marks = Some((path.to_path_buf(), lines));
        marks
    }

    fn run_mark(&mut self, path: &Path, line: usize, host: &mut dyn Host) {
        let Some((marked, lines)) = &self.marks else {
            return;
        };
        if marked != path {
            return;
        }
        let Some((_, service)) = lines.iter().find(|(l, _)| *l == line).cloned() else {
            return;
        };
        if cli::is_dockerfile(path) {
            self.build(host, path);
        } else {
            self.compose_up(host, path, service.as_deref());
        }
    }

    fn file_commands(&self, path: &Path) -> Vec<Command> {
        if cli::is_dockerfile(path) {
            vec![Command {
                id: "docker.build",
                label: tr!("docker.build").into(),
            }]
        } else if cli::is_compose_file(path) {
            vec![
                Command {
                    id: "docker.compose_up",
                    label: tr!("docker.compose_up").into(),
                },
                Command {
                    id: "docker.compose_down",
                    label: tr!("docker.compose_down").into(),
                },
            ]
        } else {
            Vec::new()
        }
    }

    fn run_file_command(&mut self, id: &str, path: &Path, host: &mut dyn Host) {
        match id {
            "docker.build" => self.build(host, path),
            "docker.compose_up" => self.compose_up(host, path, None),
            "docker.compose_down" => self.ask_compose_down(path),
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/docker/mod/tests.rs"]
mod tests;
