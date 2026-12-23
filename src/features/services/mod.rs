//! The Services tool window (Alt+8): one place for what the project runs, as IntelliJ's. The
//! run configurations come first, with how their last run went and buttons to run, stop and
//! show them; then what the plugins list ([`BuiltinPlugin::services`]): the debug session, the
//! containers of Docker, the contexts of Kubernetes, the saved connections of the Database
//! plugin. Each item opens what already shows it: its console, or the tool window of its plugin.

use crate::{
    plugins::builtin::{BuiltinPlugin, Dock, Host, RunAction, ToolWindow},
    ui,
};
use eframe::egui::{self, FontId, RichText, pos2};
use std::collections::HashSet;

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "services.view",
    title: crate::i18n::Text("services.services"),
    icon: "services",
    dock: Dock::Bottom,
    shortcut: "Alt+8",
}];

const ROW_HEIGHT: f32 = 24.0;

/// How a service goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Not running, nothing to tell (a configuration not run yet, a context).
    Idle,
    /// The current one of its kind (the context kubectl uses).
    Current,
    Running,
    /// A debugged program stopped on a breakpoint or a step.
    Paused,
    Succeeded,
    Failed(i64),
    Stopped,
}

impl State {
    /// The icon of the state; none for a state without one, or while it runs (a spinner).
    pub fn icon(self) -> Option<&'static str> {
        match self {
            Self::Succeeded => Some("success"),
            Self::Failed(_) => Some("error"),
            Self::Stopped => Some("warning"),
            Self::Idle | Self::Current | Self::Running | Self::Paused => None,
        }
    }

    pub fn describe(self) -> String {
        match self {
            Self::Idle => String::new(),
            Self::Current => tr!("services.current").into(),
            Self::Running => tr!("run_state_running").into(),
            Self::Paused => tr!("services.paused").into(),
            Self::Succeeded => tr!("run_state_succeeded").into(),
            Self::Failed(code) => trf!("run_state_failed", code = code),
            Self::Stopped => tr!("run_state_stopped").into(),
        }
    }
}

/// A line of the Services window.
#[derive(Clone)]
pub struct Item {
    /// The group it is listed under, translated, and the icon of its items.
    pub group: &'static str,
    pub icon: &'static str,
    pub label: String,
    pub state: State,
    /// The run configuration it is: its console, and the run and stop buttons.
    pub run: Option<String>,
    /// The tool window that shows it.
    pub tool: Option<&'static ToolWindow>,
}

impl Item {
    /// A run configuration, by name, and how its last run went.
    pub fn run_configuration(name: String, state: Option<State>) -> Self {
        Self {
            group: tr!("services.run_configurations"),
            icon: "run",
            label: name.clone(),
            state: state.unwrap_or(State::Idle),
            run: Some(name),
            tool: None,
        }
    }
}

/// The saved connections of the Database plugin, from its `databases.json` (a list of
/// `{ "name", "kind", "uri" }`): each one's name and the name of its kind of database. Nothing
/// when the text is not such a list.
pub fn saved_databases(text: &str) -> Vec<(String, &'static str)> {
    #[derive(serde::Deserialize)]
    struct Saved {
        name: String,
        #[serde(default)]
        kind: String,
    }
    let saved: Vec<Saved> = serde_json::from_str(text).unwrap_or_default();
    saved
        .into_iter()
        .map(|s| {
            let kind = match s.kind.as_str() {
                "mongodb" | "" => "MongoDB",
                "postgresql" => "PostgreSQL",
                "mysql" => "MySQL",
                "mariadb" => "MariaDB",
                "sqlserver" => "SQL Server",
                "oracle" => "Oracle",
                "sqlite" => "SQLite",
                "redis" => "Redis",
                _ => "",
            };
            (s.name, kind)
        })
        .collect()
}

impl Item {
    /// A saved connection of the Database plugin, which its tool window shows.
    pub fn database(name: &str, kind: &str, icon: &'static str, tool: &'static ToolWindow) -> Self {
        Self {
            group: tr!("services.databases"),
            icon,
            label: match kind {
                "" => name.to_string(),
                kind => format!("{name} · {kind}"),
            },
            state: State::Idle,
            run: None,
            tool: Some(tool),
        }
    }
}

/// A row of the tree: a group, with the number of its items, or an item by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row<'a> {
    Group(&'a str, usize),
    Item(usize),
}

/// The groups in the order their first item comes, each with its items, those of a collapsed
/// group hidden.
pub fn rows<'a>(items: &'a [Item], collapsed: &HashSet<String>) -> Vec<Row<'a>> {
    let mut groups: Vec<&str> = Vec::new();
    for item in items {
        if !groups.contains(&item.group) {
            groups.push(item.group);
        }
    }
    let mut out = Vec::new();
    for group in groups {
        let members: Vec<usize> = (0..items.len())
            .filter(|&i| items[i].group == group)
            .collect();
        out.push(Row::Group(group, members.len()));
        if !collapsed.contains(group) {
            out.extend(members.into_iter().map(Row::Item));
        }
    }
    out
}

/// What the item opens: its console, else the tool window of its plugin.
fn open(item: &Item, host: &mut dyn Host) {
    if let Some(name) = &item.run {
        if item.state != State::Idle {
            host.run_action(name, RunAction::Show);
        }
    } else if let Some(tool) = item.tool {
        host.show_tool_window(tool);
    }
}

#[derive(Default)]
pub struct ServicesPlugin {
    collapsed: HashSet<String>,
    /// The group and label of the selected item.
    selected: Option<(String, String)>,
}

impl BuiltinPlugin for ServicesPlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        "services"
    }
    fn name(&self) -> &'static str {
        tr!("services.services")
    }
    fn description(&self) -> &'static str {
        tr!("services.what_project_runs")
    }
    fn icon(&self) -> &'static str {
        "services"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        let mut items: Vec<Item> = host
            .run_configurations()
            .into_iter()
            .map(|(name, state)| Item::run_configuration(name, state))
            .collect();
        items.extend(host.plugin_services());
        let selected = self
            .selected
            .as_ref()
            .and_then(|(g, l)| items.iter().position(|i| i.group == g && i.label == *l));
        // The buttons act on the selected run configuration.
        let run = selected.and_then(|i| Some((items[i].run.clone()?, items[i].state)));
        let running = run.as_ref().is_some_and(|(_, s)| *s == State::Running);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let (icon, tip) = match running {
                true => ("rerun", tr!("services.rerun")),
                false => ("run", tr!("services.run")),
            };
            if ui::icon_button_enabled(ui, icon, run.is_some(), tip).clicked()
                && let Some((name, _)) = &run
            {
                host.run_action(name, RunAction::Run);
            }
            if ui::icon_button_enabled(ui, "stop", running, tr!("services.stop")).clicked()
                && let Some((name, _)) = &run
            {
                host.run_action(name, RunAction::Stop);
            }
            let can_open = selected.is_some_and(|i| {
                items[i].tool.is_some() || (items[i].run.is_some() && items[i].state != State::Idle)
            });
            if ui::icon_button_enabled(ui, "openNewTab", can_open, tr!("services.show")).clicked()
                && let Some(i) = selected
            {
                open(&items[i], host);
            }
            if ui::icon_button(ui, "expandAll", tr!("services.expand_all")).clicked() {
                self.collapsed.clear();
            }
            if ui::icon_button(ui, "collapseAll", tr!("services.collapse_all")).clicked() {
                self.collapsed = items.iter().map(|i| i.group.to_string()).collect();
            }
        });
        ui.add_space(4.0);
        if items.is_empty() {
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr!("services.nothing")).color(t.text_secondary))
            });
            return;
        }
        let rows = rows(&items, &self.collapsed);
        let mut toggle: Option<String> = None;
        let mut choose: Option<usize> = None;
        let mut opened: Option<usize> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in &rows[range] {
                    match *row {
                        Row::Group(group, n) => {
                            let (rect, response) = ui::row(ui, false);
                            ui::paint_chevron(
                                ui,
                                pos2(rect.left() + 12.0, rect.center().y),
                                !self.collapsed.contains(group),
                            );
                            let end = ui::paint_text(
                                ui,
                                rect,
                                rect.left() + 26.0,
                                group,
                                t.text,
                                ui::semibold(12.5),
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
                                toggle = Some(group.to_string());
                            }
                        }
                        Row::Item(i) => {
                            let item = &items[i];
                            let (rect, response) = ui::row(ui, selected == Some(i));
                            let center = pos2(rect.left() + 36.0, rect.center().y);
                            match (item.state, item.state.icon()) {
                                (State::Running, _) => {
                                    let r = egui::Rect::from_center_size(
                                        center,
                                        egui::vec2(14.0, 14.0),
                                    );
                                    egui::Spinner::new().paint_at(ui, r);
                                }
                                (_, Some(icon)) => ui::paint_icon(
                                    ui,
                                    icon,
                                    egui::Rect::from_center_size(center, egui::vec2(16.0, 16.0)),
                                ),
                                (_, None) => ui::paint_icon(
                                    ui,
                                    item.icon,
                                    egui::Rect::from_center_size(center, egui::vec2(16.0, 16.0)),
                                ),
                            }
                            let font = if item.state == State::Current {
                                ui::semibold(13.0)
                            } else {
                                FontId::proportional(13.0)
                            };
                            let end = ui::paint_text(
                                ui,
                                rect,
                                rect.left() + 50.0,
                                &item.label,
                                t.text,
                                font,
                            );
                            ui::paint_text(
                                ui,
                                rect,
                                end + 8.0,
                                &item.state.describe(),
                                t.text_secondary,
                                FontId::proportional(12.0),
                            );
                            if response.clicked() {
                                choose = Some(i);
                            }
                            if response.double_clicked() {
                                opened = Some(i);
                            }
                        }
                    }
                }
            });
        if let Some(group) = toggle
            && !self.collapsed.remove(&group)
        {
            self.collapsed.insert(group);
        }
        if let Some(i) = choose {
            self.selected = Some((items[i].group.to_string(), items[i].label.clone()));
        }
        if let Some(i) = opened {
            open(&items[i], host);
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/services/mod_tests.rs"]
mod tests;
