//! Profile, as in IntelliJ: a run configuration runs under the sampling profiler of its
//! language (Node.js `--cpu-prof`, py-spy, `go test -cpuprofile`, dotnet-trace, Java Flight
//! Recorder, samply for Rust, C, C++ and Go programs), then the Profiler window shows where the
//! time went, as a flame graph and as a list of the functions with their own and total times.
//! A `.cpuprofile` or speedscope file of the project opens there too, and so does a profile of
//! the Firefox Profiler that samply saved, which can still be opened in the browser.

pub mod gecko;
pub mod jfr;
pub mod launch;
pub mod pprof;
pub mod profile;

use crate::features::coverage::watch::{End, RunWatch};
use crate::plugins::builtin::{BuiltinPlugin, Command, Dock, Host, ToolWindow};
use eframe::egui::{self, Color32, FontId, Rect, RichText, Sense, pos2, vec2};
use launch::Output;
use profile::Profile;
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "profiler.profile",
    title: crate::i18n::Text("profiler.profiler"),
    icon: "profiler",
    dock: Dock::Bottom,
    shortcut: "",
}];

const FRAME_HEIGHT: f32 = 18.0;
const ROW_HEIGHT: f32 = 22.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    Flame,
    Hot,
}

#[derive(Default)]
pub struct ProfilerPlugin {
    root: PathBuf,
    ctx: egui::Context,
    profile: Option<(String, Profile)>,
    loading: Option<Receiver<Result<Profile, String>>>,
    /// What is being read.
    title: String,
    error: Option<String>,
    info: Option<String>,
    watch: Option<(RunWatch, Output)>,
    view: View,
    /// The node the flame graph is zoomed on.
    focus: usize,
    /// The file of the profile shown, when it is one the Firefox Profiler opens (samply).
    file: Option<PathBuf>,
    /// The file being read.
    reading: Option<PathBuf>,
    show: bool,
}

/// Reads a profile file, in the background: gzipped or not, with the names samply wrote next to
/// it for its native functions.
fn read_file(path: &Path) -> Result<Profile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let text = text_of(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    let symbols = std::fs::read_to_string(launch::symbols_file(path))
        .ok()
        .and_then(|text| gecko::Symbols::read(&text).ok());
    match symbols {
        Some(symbols) => profile::read_with(&text, Some(&symbols)),
        None => profile::read(&text),
    }
}

/// The text of a file, unzipped when it is gzipped (samply's `.json.gz`). A file PowerShell
/// wrote may be in UTF-16 (`>` of Windows PowerShell) or start with the mark of UTF-8
/// (`Out-File -Encoding utf8`).
pub fn text_of(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        use std::io::Read;
        let mut text = String::new();
        flate2::read::GzDecoder::new(bytes)
            .read_to_string(&mut text)
            .map_err(|e| e.to_string())?;
        return Ok(text);
    }
    if let Some(rest) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<u16> = rest
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        return String::from_utf16(&units).map_err(|e| e.to_string());
    }
    let bytes = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes);
    String::from_utf8(bytes.to_vec()).map_err(|e| e.to_string())
}

/// Whether the Firefox Profiler opens this file (the profiles samply saves).
fn opens_in_browser(path: &Path) -> bool {
    path.to_string_lossy().to_lowercase().ends_with(".json.gz")
}

/// The color of a function in the flame graph: warm, the same for the same name.
fn flame_color(name: &str, dark: bool) -> Color32 {
    use std::hash::BuildHasher;
    let hash = foldhash::fast::FixedState::with_seed(7).hash_one(name);
    let r = 205 + (hash % 50) as u8;
    let g = 90 + ((hash >> 8) % 120) as u8;
    let b = 40 + ((hash >> 16) % 40) as u8;
    let color = Color32::from_rgb(r, g, b);
    if dark {
        color.gamma_multiply(0.8)
    } else {
        color
    }
}

impl ProfilerPlugin {
    fn open(&mut self, path: PathBuf, title: String) {
        let (tx, rx) = mpsc::channel();
        let ctx = self.ctx.clone();
        self.reading = Some(path.clone());
        std::thread::spawn(move || {
            let _ = tx.send(read_file(&path));
            ctx.request_repaint();
        });
        self.loading = Some(rx);
        self.title = title;
        self.error = None;
        self.info = None;
        self.show = true;
    }

    /// Profiles the configuration of the run widget, or the current file.
    fn profile_selected(&mut self, host: &mut dyn Host) {
        let root = host.root().to_path_buf();
        let (name, command, folder) = match host.selected_run() {
            Some(selected) => selected,
            None => match host.active_file().and_then(|f| file_command(&f, &root)) {
                Some(found) => found,
                None => {
                    let text = tr!("profiler.choose_config").to_string();
                    host.balloon(tr!("profiler.profiler"), text, true);
                    return;
                }
            },
        };
        let dir = match folder.trim().trim_matches(['/', '\\']) {
            "" => root.clone(),
            folder => root.join(folder),
        };
        match launch::command_line(&command, &dir, &root) {
            Ok((line, output)) => {
                let name = trf!("profiler.profile_config", name = name);
                let line = crate::plugins::line_in(&dir, &root, line);
                let files = match &output {
                    Output::CpuProfiles(dir) => vec![dir.clone()],
                    Output::Speedscope(file) | Output::Samply(file) | Output::File(file) => {
                        vec![file.clone()]
                    }
                };
                self.error = None;
                self.info = None;
                self.watch = Some((RunWatch::new(name.clone(), files), output));
                host.run_configuration(name, line);
            }
            Err(error) => {
                self.error = Some(error.clone());
                self.show = true;
                host.balloon(tr!("profiler.profiler"), error, true);
            }
        }
    }

    fn poll_watch(&mut self, host: &mut dyn Host) {
        let Some((watch, _)) = &mut self.watch else {
            return;
        };
        let Some(end) = watch.poll(&self.ctx, host) else {
            return;
        };
        let (watch, output) = self.watch.take().expect("watched");
        let file = match output {
            Output::CpuProfiles(dir) => launch::largest_profile(&dir),
            Output::Speedscope(file) | Output::Samply(file) | Output::File(file) => {
                Some(file).filter(|f| f.is_file())
            }
        };
        match (end, file) {
            (End::Written, Some(file)) => self.open(file, watch.name),
            (End::GaveUp, _) => {}
            _ => {
                self.error = Some(tr!("profiler.no_profile_written").into());
                self.show = true;
            }
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = crate::ui::theme(ui.ctx());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if crate::ui::icon_button(ui, "profiler", tr!("profiler.profile")).clicked() {
                self.profile_selected(host);
            }
            let some = self.profile.is_some();
            if crate::ui::icon_button_enabled(ui, "close", some, tr!("profiler.close")).clicked() {
                self.profile = None;
                self.file = None;
                self.focus = 0;
            }
            if let Some(file) = &self.file
                && ui
                    .button(tr!("profiler.open_in_browser"))
                    .on_hover_text(tr!("profiler.open_in_browser_tip"))
                    .clicked()
            {
                host.run_in_new_terminal(launch::browser_command(file));
            }
            ui.add_space(8.0);
            for (view, label) in [
                (View::Flame, tr!("profiler.flame_graph")),
                (View::Hot, tr!("profiler.hot_functions")),
            ] {
                if ui.selectable_label(self.view == view, label).clicked() {
                    self.view = view;
                }
            }
            if self.focus != 0
                && self.view == View::Flame
                && ui.button(tr!("profiler.reset_zoom")).clicked()
            {
                self.focus = 0;
            }
            if let Some((title, profile)) = &self.profile {
                let text = trf!(
                    "profiler.summary",
                    title = title,
                    total = profile::shown(profile.total(), profile.unit)
                );
                ui.label(RichText::new(text).small().color(t.text_secondary));
            }
        });
    }

    fn flame(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = crate::ui::theme(ui.ctx());
        let nodes = self.profile.as_ref().map_or(0, |(_, p)| p.nodes.len());
        if self.focus >= nodes {
            self.focus = 0;
        }
        let focus = self.focus;
        let Some((_, profile)) = &self.profile else {
            return;
        };
        let mut zoom: Option<usize> = None;
        let mut source: Option<usize> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let width = ui.available_width();
                // The calls above the focus, full width, then the focus and what it calls.
                let above = profile.path(focus);
                let depth = max_depth(profile, focus) + above.len() - 1;
                let (area, response) = ui
                    .allocate_exact_size(vec2(width, depth as f32 * FRAME_HEIGHT), Sense::click());
                let painter = ui.painter_at(area);
                let hover = ui.ctx().pointer_hover_pos().filter(|p| area.contains(*p));
                let mut hovered: Option<usize> = None;
                let mut boxes: Vec<(usize, Rect)> = Vec::new();
                for (row, node) in above.iter().enumerate().take(above.len() - 1) {
                    let rect = Rect::from_min_size(
                        pos2(area.left(), area.top() + row as f32 * FRAME_HEIGHT),
                        vec2(width, FRAME_HEIGHT - 1.0),
                    );
                    boxes.push((*node, rect));
                }
                let mut stack = vec![(focus, above.len() - 1, area.left(), width)];
                while let Some((node, row, x, w)) = stack.pop() {
                    let rect = Rect::from_min_size(
                        pos2(x, area.top() + row as f32 * FRAME_HEIGHT),
                        vec2(w.max(1.0), FRAME_HEIGHT - 1.0),
                    );
                    boxes.push((node, rect));
                    let total = profile.nodes[node].total.max(f64::MIN_POSITIVE);
                    let mut at = x;
                    for child in &profile.nodes[node].children {
                        let cw = (profile.nodes[*child].total / total) as f32 * w;
                        if cw >= 1.0 {
                            stack.push((*child, row + 1, at, cw));
                        }
                        at += cw;
                    }
                }
                for (node, rect) in &boxes {
                    let frame = &profile.frames[profile.nodes[*node].frame];
                    let dimmed = above.contains(node) && *node != focus;
                    let mut fill = flame_color(&frame.name, t.dark);
                    if dimmed {
                        fill = fill.gamma_multiply(0.45);
                    }
                    painter.rect_filled(*rect, 2.0, fill);
                    if rect.width() > 24.0 {
                        let galley = painter.layout_no_wrap(
                            frame.name.clone(),
                            FontId::proportional(11.5),
                            Color32::BLACK,
                        );
                        let at = pos2(rect.left() + 4.0, rect.center().y - galley.size().y / 2.0);
                        painter.with_clip_rect(rect.shrink2(vec2(3.0, 0.0))).galley(
                            at,
                            galley,
                            Color32::BLACK,
                        );
                    }
                    if hover.is_some_and(|p| rect.contains(p)) {
                        hovered = Some(*node);
                    }
                }
                if let Some(node) = hovered {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                    if response.double_clicked() {
                        source = Some(node);
                    } else if response.clicked() {
                        zoom = Some(node);
                    }
                    let n = &profile.nodes[node];
                    let frame = &profile.frames[n.frame];
                    let share = n.total * 100.0 / profile.total().max(f64::MIN_POSITIVE);
                    let mut text = format!(
                        "{}\n{}",
                        frame.name,
                        trf!(
                            "profiler.node_times",
                            total = profile::shown(n.total, profile.unit),
                            share = format!("{share:.1}"),
                            own = profile::shown(n.own, profile.unit)
                        )
                    );
                    if let Some(file) = &frame.file {
                        text.push_str(&format!("\n{file}:{}", frame.line.unwrap_or(0)));
                    }
                    egui::Tooltip::always_open(
                        ui.ctx().clone(),
                        ui.layer_id(),
                        ui.scope_id().with("flame_tip"),
                        hover.unwrap_or_default(),
                    )
                    .show(|ui| ui.label(text));
                }
            });
        if let Some(node) = zoom {
            self.focus = node;
        }
        if let Some(node) = source {
            let frame = self
                .profile
                .as_ref()
                .map(|(_, p)| p.frames[p.nodes[node].frame].clone());
            if let Some(frame) = frame {
                open_source(&frame, host);
            }
        }
    }

    fn hot(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = crate::ui::theme(ui.ctx());
        let Some((_, profile)) = &self.profile else {
            return;
        };
        let hot = profile.hot();
        let total = profile.total().max(f64::MIN_POSITIVE);
        let mut open: Option<usize> = None;
        ui.horizontal(|ui| {
            let header = |text: &str| RichText::new(text).small().color(t.text_secondary);
            ui.label(header(tr!("profiler.function")));
        });
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, hot.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for entry in &hot[range] {
                    let frame = &profile.frames[entry.frame];
                    let (rect, response) = crate::ui::row(ui, false);
                    let name_rect = rect.with_max_x(rect.right() - 220.0);
                    let end = crate::ui::paint_text(
                        ui,
                        name_rect,
                        rect.left() + 8.0,
                        &frame.name,
                        t.text,
                        FontId::proportional(12.5),
                    );
                    if let Some(file) = &frame.file {
                        let file = file.rsplit(['/', '\\']).next().unwrap_or(file);
                        let place = format!("{file}:{}", frame.line.unwrap_or(0));
                        crate::ui::paint_text(
                            ui,
                            name_rect,
                            end + 8.0,
                            &place,
                            t.text_secondary,
                            FontId::proportional(12.0),
                        );
                    }
                    let painter = ui.painter();
                    let column = |x: f32, value: f64| {
                        let text = format!(
                            "{} ({:.1}%)",
                            profile::shown(value, profile.unit),
                            value * 100.0 / total
                        );
                        painter.text(
                            pos2(x, rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            text,
                            FontId::proportional(12.0),
                            t.text,
                        );
                    };
                    column(rect.right() - 118.0, entry.own);
                    column(rect.right() - 8.0, entry.total);
                    let response = response.on_hover_text(trf!(
                        "profiler.hot_tip",
                        own = profile::shown(entry.own, profile.unit),
                        total = profile::shown(entry.total, profile.unit)
                    ));
                    if response.clicked() {
                        open = Some(entry.frame);
                    }
                }
            });
        if let Some(frame) = open {
            let frame = profile.frames[frame].clone();
            open_source(&frame, host);
        }
    }
}

/// How deep the calls under a node go.
fn max_depth(profile: &Profile, node: usize) -> usize {
    let mut deepest = 0;
    let mut stack = vec![(node, 1)];
    while let Some((n, depth)) = stack.pop() {
        deepest = deepest.max(depth);
        stack.extend(profile.nodes[n].children.iter().map(|c| (*c, depth + 1)));
    }
    deepest
}

/// The file of a function, as the profiler names it: a path or a `file://` address.
pub fn source_path(file: &str) -> Option<PathBuf> {
    let path = match file.strip_prefix("file://") {
        // `file:///C:/x` on Windows, `file:///home/x` elsewhere.
        Some(rest) if cfg!(windows) => rest.trim_start_matches('/').to_string(),
        Some(rest) => rest.to_string(),
        None => file.to_string(),
    };
    let path = path.replace("%20", " ");
    let path = PathBuf::from(path);
    path.is_file().then_some(path)
}

fn open_source(frame: &profile::Frame, host: &mut dyn Host) {
    let Some(file) = frame.file.as_deref() else {
        return;
    };
    let path = source_path(file).or_else(|| {
        let joined = host.root().join(file);
        joined.is_file().then_some(joined)
    });
    if let Some(path) = path {
        let line = frame.line.unwrap_or(1).saturating_sub(1) as usize;
        host.open_at(path, line, 0, 0);
    }
}

/// The command that runs a file by itself, for Profile without a configuration: its name, the
/// command and the folder it runs in.
fn file_command(path: &Path, root: &Path) -> Option<(String, String, String)> {
    crate::features::coverage::file_command(path, root)
}

/// A profile file the window can open.
fn is_profile(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name.ends_with(".cpuprofile")
        || name.ends_with(".speedscope.json")
        || opens_in_browser(path) && name.contains("profile")
}

impl BuiltinPlugin for ProfilerPlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        "profiler"
    }
    fn name(&self) -> &'static str {
        tr!("profiler.profiler")
    }
    fn description(&self) -> &'static str {
        tr!("profiler.description")
    }
    fn icon(&self) -> &'static str {
        "profiler"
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
        }
        if let Some(rx) = &self.loading
            && let Ok(result) = rx.try_recv()
        {
            self.loading = None;
            match result {
                Ok(profile) => {
                    self.profile = Some((std::mem::take(&mut self.title), profile));
                    self.file = self.reading.take().filter(|f| opens_in_browser(f));
                    self.focus = 0;
                }
                Err(error) => self.error = Some(error),
            }
        }
        self.poll_watch(host);
        if std::mem::take(&mut self.show) {
            host.show_tool_window(&TOOL_WINDOWS[0]);
        }
    }

    fn commands(&self) -> Vec<Command> {
        vec![Command {
            id: "profile",
            label: tr!("profiler.profile").into(),
        }]
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        if id == "profile" {
            self.profile_selected(host);
        }
    }

    fn file_commands(&self, path: &Path) -> Vec<Command> {
        match is_profile(path) {
            true => vec![Command {
                id: "open",
                label: tr!("profiler.open_profile").into(),
            }],
            false => Vec::new(),
        }
    }

    fn run_file_command(&mut self, id: &str, path: &Path, _host: &mut dyn Host) {
        if id == "open" {
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            self.open(path.to_path_buf(), title);
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = crate::ui::theme(ui.ctx());
        self.toolbar(ui, host);
        if let Some(error) = &self.error {
            ui.add_space(6.0);
            ui.label(RichText::new(error).color(t.error));
        }
        if let Some(info) = &self.info {
            ui.add_space(6.0);
            ui.label(RichText::new(info).color(t.text_secondary));
        }
        if self.loading.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(tr!("profiler.reading")).color(t.text_secondary));
            });
        } else if let Some((watch, _)) = &self.watch {
            ui.horizontal(|ui| {
                ui.spinner();
                let text = trf!("profiler.waiting", name = watch.name);
                ui.label(RichText::new(text).color(t.text_secondary));
            });
        }
        if self.profile.is_none() {
            if self.error.is_none() && self.loading.is_none() && self.watch.is_none() {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new(tr!("profiler.no_profile_yet")).color(t.text_secondary))
                });
            }
            return;
        }
        ui.add_space(4.0);
        match self.view {
            View::Flame => self.flame(ui, host),
            View::Hot => self.hot(ui, host),
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/profiler/mod_tests.rs"]
mod tests;
