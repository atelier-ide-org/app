//! The dialogs of the debugger: Breakpoints (Ctrl+Shift+F8), which lists the breakpoints, edits
//! their condition, hit count and message, and chooses the exceptions to stop on; and Attach to
//! Process (Ctrl+Alt+F5).

use super::{
    adapters::attach::{self, Attach, Kind, Local},
    breakpoints::Breakpoints,
    model::Breakpoint,
    settings::Settings,
};
use crate::ui;
use eframe::egui::{self, Align, Layout, RichText, TextEdit, pos2};
use std::{
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver},
};

/// What the Breakpoints dialog asks of the plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The settings of a breakpoint of a file.
    Update(PathBuf, Breakpoint),
    Remove(PathBuf, usize),
    /// A kind of exception of an adapter (`adapterID`, filter) turned on or off.
    Exception(String, String, bool),
    /// Opens the file of a breakpoint at its line.
    Show(PathBuf, usize),
    /// A breakpoint of a file turned on or off.
    Enable(PathBuf, usize, bool),
    /// Mute Breakpoints turned on or off.
    Mute(bool),
}

/// The fields of a breakpoint as they are typed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Fields {
    pub condition: String,
    pub hit_condition: String,
    pub log: bool,
    pub message: String,
}

impl Fields {
    pub fn of(breakpoint: &Breakpoint) -> Self {
        Self {
            condition: breakpoint.condition.clone().unwrap_or_default(),
            hit_condition: breakpoint.hit_condition.clone().unwrap_or_default(),
            log: breakpoint.log_message.is_some(),
            message: breakpoint.log_message.clone().unwrap_or_default(),
        }
    }

    /// The breakpoint of `line` with these settings; an empty field is none.
    pub fn breakpoint(&self, line: usize) -> Breakpoint {
        let some = |text: &str| Some(text.trim().to_string()).filter(|t| !t.is_empty());
        Breakpoint {
            line,
            condition: some(&self.condition),
            hit_condition: some(&self.hit_condition),
            log_message: if self.log { some(&self.message) } else { None },
            disabled: false,
        }
    }
}

/// The name of an adapter, for the exceptions it stops on.
pub fn adapter_name(id: &str) -> &str {
    match id {
        "codelldb" => "Rust (codelldb)",
        "pwa-node" => "Node.js",
        "debugpy" => "Python",
        "java" => "Java",
        other => other,
    }
}

/// A short text of what a breakpoint does besides stopping, for the list.
pub fn summary(breakpoint: &Breakpoint) -> String {
    let mut parts = Vec::new();
    if let Some(condition) = &breakpoint.condition {
        parts.push(format!("if {condition}"));
    }
    if let Some(hits) = &breakpoint.hit_condition {
        parts.push(trf!("debugging.hits_summary", hits = hits));
    }
    if let Some(message) = &breakpoint.log_message {
        parts.push(trf!("debugging.log_summary", message = message));
    }
    parts.join(" · ")
}

/// The Breakpoints dialog: the list on the left, the breakpoint chosen on the right.
#[derive(Default)]
pub struct BreakpointsDialog {
    /// The breakpoint shown: its file and its line.
    selected: Option<(PathBuf, usize)>,
    fields: Fields,
}

impl BreakpointsDialog {
    /// The dialog, with the breakpoint of `line` of `path` chosen when there is one.
    pub fn open(breakpoints: &Breakpoints, at: Option<(&Path, usize)>) -> Self {
        let mut dialog = Self::default();
        let first = (breakpoints.all().iter())
            .flat_map(|(path, all)| all.iter().map(move |b| (path.clone(), b.line)))
            .min();
        let chosen = at
            .filter(|(path, line)| breakpoints.at(path, *line).is_some())
            .map(|(path, line)| (path.to_path_buf(), line))
            .or(first);
        if let Some((path, line)) = chosen {
            dialog.select(breakpoints, path, line);
        }
        dialog
    }

    fn select(&mut self, breakpoints: &Breakpoints, path: PathBuf, line: usize) {
        self.fields = breakpoints
            .at(&path, line)
            .map(Fields::of)
            .unwrap_or_default();
        self.selected = Some((path, line));
    }

    /// The breakpoint shown, when its settings were changed.
    fn edited(&self, breakpoints: &Breakpoints) -> Option<Change> {
        let (path, line) = self.selected.clone()?;
        let before = breakpoints.at(&path, line)?;
        // Whether it is on is changed by its check, at once, not by the fields.
        let now = Breakpoint {
            disabled: before.disabled,
            ..self.fields.breakpoint(line)
        };
        (*before != now).then_some(Change::Update(path, now))
    }

    /// Draws the dialog. `supports` tells whether the adapter of the session that runs has a
    /// capability; none without a session. Gives the changes, and whether it is to close.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        breakpoints: &Breakpoints,
        settings: &Settings,
        supports: Option<&dyn Fn(&str) -> bool>,
    ) -> (Vec<Change>, bool) {
        let mut changes = Vec::new();
        let t = ui::theme(ctx);
        let mut sorted: Vec<(&PathBuf, &Breakpoint)> = (breakpoints.all().iter())
            .flat_map(|(path, all)| all.iter().map(move |b| (path, b)))
            .collect();
        sorted.sort_by(|a, b| (a.0, a.1.line).cmp(&(b.0, b.1.line)));
        let modal = ui::modal(ctx, "debugging_breakpoints").show(ctx, |ui| {
            ui.set_width(760.0);
            ui::dialog_title(ui, tr!("debugging.breakpoints"));
            let mut pick = None;
            ui.horizontal_top(|ui| {
                ui.allocate_ui(egui::vec2(330.0, 380.0), |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("debugging_breakpoint_list")
                        .auto_shrink([false, false])
                        .max_height(380.0)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui::section(ui, tr!("debugging.line_breakpoints"));
                            if sorted.is_empty() {
                                let none = RichText::new(tr!("debugging.no_breakpoints"));
                                ui.label(none.color(t.text_secondary));
                            }
                            for (path, breakpoint) in &sorted {
                                let on = self.selected.as_ref()
                                    == Some(&((*path).clone(), breakpoint.line));
                                let (rect, response) = ui::row(ui, on);
                                // The check of the row turns the breakpoint on or off.
                                let mut enabled = !breakpoint.disabled;
                                let check = egui::Rect::from_center_size(
                                    pos2(rect.left() + 14.0, rect.center().y),
                                    egui::vec2(16.0, 16.0),
                                );
                                if ui
                                    .put(check, egui::Checkbox::without_text(&mut enabled))
                                    .on_hover_text(tr!("debugging.enabled"))
                                    .changed()
                                {
                                    changes.push(Change::Enable(
                                        (*path).clone(),
                                        breakpoint.line,
                                        enabled,
                                    ));
                                }
                                let name = path.file_name().unwrap_or_default().to_string_lossy();
                                let mut text = format!("{name}:{}", breakpoint.line + 1);
                                let more = summary(breakpoint);
                                if !more.is_empty() {
                                    text = format!("{text}  {more}");
                                }
                                let width = rect.width() - 40.0;
                                let font = egui::FontId::proportional(12.5);
                                let color = if breakpoint.disabled {
                                    t.text_secondary
                                } else {
                                    t.text
                                };
                                let galley = ui::elided(ui, &text, font, color, width);
                                let at = pos2(
                                    rect.left() + 30.0,
                                    rect.center().y - galley.size().y / 2.0,
                                );
                                ui.painter().galley(at, galley, color);
                                let response = response.on_hover_text(path.display().to_string());
                                if response.clicked() {
                                    pick = Some(((*path).clone(), breakpoint.line));
                                }
                                if response.double_clicked() {
                                    changes.push(Change::Show((*path).clone(), breakpoint.line));
                                }
                            }
                            ui.add_space(4.0);
                            let mut muted = settings.muted();
                            if ui::checkbox(ui, &mut muted, tr!("debugging.mute_breakpoints"))
                                .clicked()
                            {
                                changes.push(Change::Mute(muted));
                            }
                            ui.add_space(10.0);
                            ui::section(ui, tr!("debugging.exception_breakpoints"));
                            let mut adapters: Vec<_> = settings.exceptions().iter().collect();
                            adapters.sort_by_key(|(id, _)| *id);
                            if adapters.iter().all(|(_, e)| e.filters.is_empty()) {
                                let none = RichText::new(tr!("debugging.no_exception_filters"));
                                ui.label(none.color(t.text_secondary));
                            }
                            ui.spacing_mut().item_spacing.y = 2.0;
                            for (adapter, known) in adapters {
                                if known.filters.is_empty() {
                                    continue;
                                }
                                ui.label(RichText::new(adapter_name(adapter)).strong());
                                let on = known.on();
                                for filter in &known.filters {
                                    let mut checked = on.contains(&filter.id);
                                    if ui::checkbox(ui, &mut checked, &filter.label).clicked() {
                                        changes.push(Change::Exception(
                                            adapter.clone(),
                                            filter.id.clone(),
                                            checked,
                                        ));
                                    }
                                }
                            }
                        });
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_width(390.0);
                    self.editor(ui, breakpoints, supports, &mut changes);
                });
            });
            let (ok, cancel) = ui::dialog_buttons(ui, tr!("debugging.done"));
            if let Some((path, line)) = pick {
                // What was typed for the one shown is kept before another is shown.
                changes.extend(self.edited(breakpoints));
                self.select(breakpoints, path, line);
            }
            (ok, cancel)
        });
        let (ok, cancel) = modal.inner;
        if ok {
            changes.extend(self.edited(breakpoints));
        }
        (changes, ok || cancel || modal.should_close())
    }

    /// The fields of the breakpoint shown.
    fn editor(
        &mut self,
        ui: &mut egui::Ui,
        breakpoints: &Breakpoints,
        supports: Option<&dyn Fn(&str) -> bool>,
        changes: &mut Vec<Change>,
    ) {
        let t = ui::theme(ui.ctx());
        let Some((path, line)) = self.selected.clone() else {
            let none = RichText::new(tr!("debugging.choose_breakpoint"));
            ui.label(none.color(t.text_secondary));
            return;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{name}:{}", line + 1)).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui::button(ui, tr!("debugging.remove")).clicked() {
                    changes.push(Change::Remove(path.clone(), line));
                    self.selected = None;
                }
            });
        });
        let mut enabled = breakpoints.at(&path, line).is_some_and(|b| !b.disabled);
        if ui::checkbox(ui, &mut enabled, tr!("debugging.enabled")).clicked() {
            changes.push(Change::Enable(path.clone(), line, enabled));
        }
        ui.add_space(6.0);
        // What the adapter of the session does not take is said, not hidden: it is kept for
        // the adapters that do.
        let unsupported = |capability: &str| supports.is_some_and(|s| !s(capability));
        let field = |ui: &mut egui::Ui, text: &mut String, hint: &str, id: &str| {
            ui.add(
                TextEdit::singleline(text)
                    .id_salt(id)
                    .hint_text(hint)
                    .desired_width(f32::INFINITY),
            );
        };
        ui.label(tr!("debugging.condition"));
        field(
            ui,
            &mut self.fields.condition,
            tr!("debugging.condition_hint"),
            "debugging_condition",
        );
        if unsupported("supportsConditionalBreakpoints") {
            note(ui, tr!("debugging.no_conditions"));
        }
        ui.add_space(6.0);
        ui.label(tr!("debugging.hit_count"));
        field(
            ui,
            &mut self.fields.hit_condition,
            tr!("debugging.hit_count_hint"),
            "debugging_hit_count",
        );
        if unsupported("supportsHitConditionalBreakpoints") {
            note(ui, tr!("debugging.no_hit_counts"));
        }
        ui.add_space(6.0);
        ui::checkbox(ui, &mut self.fields.log, tr!("debugging.log_instead"));
        ui.add_enabled_ui(self.fields.log, |ui| {
            field(
                ui,
                &mut self.fields.message,
                tr!("debugging.log_hint"),
                "debugging_log_message",
            );
        });
        if unsupported("supportsLogPoints") {
            note(ui, tr!("debugging.no_log_points"));
        }
    }
}

fn note(ui: &mut egui::Ui, text: &str) {
    let t = ui::theme(ui.ctx());
    ui.label(RichText::new(text).color(t.warning).size(11.5));
}

/// The Attach to Process dialog: the processes of this machine, filtered by what is typed.
pub struct AttachDialog {
    filter: String,
    /// None while they are read.
    processes: Option<Vec<Local>>,
    reading: Option<Receiver<Vec<Local>>>,
    selected: Option<u32>,
    /// The port of a Node.js inspector to attach to instead.
    port: String,
    /// The filter was given the keyboard.
    focused: bool,
}

impl AttachDialog {
    /// Opens the dialog; the processes are read on a thread, the window repainted once they are.
    pub fn open(ctx: &egui::Context) -> Self {
        let mut dialog = Self {
            filter: String::new(),
            processes: None,
            reading: None,
            selected: None,
            port: attach::INSPECTOR_PORT.to_string(),
            focused: false,
        };
        dialog.refresh(ctx);
        dialog
    }

    fn refresh(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = sender.send(attach::processes());
            ctx.request_repaint();
        });
        self.reading = Some(receiver);
    }

    /// Draws the dialog. Gives what to attach to once chosen, and whether it is to close.
    pub fn show(&mut self, ctx: &egui::Context) -> (Option<Attach>, bool) {
        if let Some(read) = self.reading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.processes = Some(read);
            self.reading = None;
        }
        let t = ui::theme(ctx);
        let mut chosen = None;
        let mut refresh = false;
        let modal = ui::modal(ctx, "debugging_attach").show(ctx, |ui| {
            ui.set_width(640.0);
            ui::dialog_title(ui, tr!("debugging.attach_title"));
            ui.horizontal(|ui| {
                let field = TextEdit::singleline(&mut self.filter)
                    .id_salt("debugging_attach_filter")
                    .hint_text(tr!("debugging.attach_filter"))
                    .desired_width(ui.available_width() - 40.0);
                let field = ui.add(field);
                if !std::mem::replace(&mut self.focused, true) {
                    field.request_focus();
                }
                refresh |= ui::icon_button(ui, "refresh", tr!("debugging.refresh")).clicked();
            });
            ui.add_space(4.0);
            let words: Vec<String> = (self.filter.split_whitespace())
                .map(str::to_lowercase)
                .collect();
            egui::ScrollArea::vertical()
                .id_salt("debugging_attach_list")
                .auto_shrink([false, false])
                .max_height(340.0)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let Some(processes) = &self.processes else {
                        ui.add(egui::Spinner::new());
                        return;
                    };
                    for local in processes.iter().filter(|p| matches(p, &words)) {
                        let on = self.selected == Some(local.pid);
                        let (rect, response) = ui::row(ui, on);
                        let kind = match local.kind {
                            Kind::Native => tr!("debugging.attach_native"),
                            Kind::Node => "Node.js",
                            Kind::Python => "Python",
                        };
                        let text = format!("{}  {}  ·  {kind}", local.pid, local.name);
                        let font = egui::FontId::proportional(12.5);
                        let galley = ui::elided(ui, &text, font, t.text, rect.width() - 16.0);
                        let at = pos2(rect.left() + 8.0, rect.center().y - galley.size().y / 2.0);
                        ui.painter().galley(at, galley, t.text);
                        let response = response.on_hover_text(local.command.join(" "));
                        if response.clicked() {
                            self.selected = Some(local.pid);
                        }
                        if response.double_clicked() {
                            chosen = Some(Attach::Process(local.clone()));
                        }
                    }
                });
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(tr!("debugging.attach_inspector"));
                ui.add(
                    TextEdit::singleline(&mut self.port)
                        .id_salt("debugging_attach_port")
                        .desired_width(70.0),
                );
                if ui::button(ui, tr!("debugging.attach")).clicked()
                    && let Ok(port) = self.port.trim().parse::<u16>()
                {
                    chosen = Some(Attach::Inspector(port));
                }
            });
            note(ui, tr!("debugging.attach_note"));
            ui::dialog_buttons(ui, tr!("debugging.attach"))
        });
        if refresh {
            self.processes = None;
            self.refresh(ctx);
        }
        let (ok, cancel) = modal.inner;
        if ok && chosen.is_none() {
            let selected = (self.processes.iter().flatten()).find(|p| Some(p.pid) == self.selected);
            chosen = selected.cloned().map(Attach::Process);
        }
        let close = chosen.is_some() || cancel || modal.should_close();
        (chosen, close)
    }
}

/// Whether a process has every word typed in its number, its name or its command line.
pub fn matches(local: &Local, words: &[String]) -> bool {
    let text = format!("{} {} {}", local.pid, local.name, local.command.join(" ")).to_lowercase();
    words.iter().all(|word| text.contains(word.as_str()))
}

#[cfg(test)]
#[path = "../../../test/features/debugging/dialogs_tests.rs"]
mod tests;
