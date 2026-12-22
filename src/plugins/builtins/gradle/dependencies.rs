//! The Dependencies node of a Gradle project, as IntelliJ's Gradle tool window shows it: the
//! configurations of the project (`compileClasspath`, `runtimeClasspath`…) and the tree of their
//! resolved dependencies, from the report of `gradle dependencies`. The report is asked for in
//! the background the first time the node is opened.

use super::{GradlePlugin, background_program, task_path};
use crate::ui;
use eframe::egui::{self, FontId};
use std::{
    path::Path,
    process::Stdio,
    thread::{self, JoinHandle},
};

/// A dependency of the report, with those it brings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Dependency {
    /// `group:artifact`, or `project :lib`.
    pub name: String,
    /// The version asked for (`1.0`, `{strictly 1.0}`), empty when the build gives none.
    pub requested: String,
    /// The version Gradle chose when it is not the one asked for (`-> 2.0`), or the project
    /// that replaces the module.
    pub resolved: Option<String>,
    /// `(*)`: brought again, its dependencies are listed where it first appears.
    pub repeated: bool,
    /// `(c)`: a constraint, not a dependency.
    pub constraint: bool,
    /// `(n)`: it cannot be resolved (a configuration that only declares).
    pub unresolved: bool,
    /// `FAILED`: Gradle could not find it.
    pub failed: bool,
    pub children: Vec<Dependency>,
}

impl Dependency {
    /// The version used: the one Gradle chose, else the one asked for.
    pub fn version(&self) -> &str {
        self.resolved.as_deref().unwrap_or(&self.requested)
    }

    /// The text after the name: `1.0`, `1.0 → 2.0`, then the marks of the report.
    pub fn detail(&self) -> String {
        let mut out = match (&self.resolved, self.requested.is_empty()) {
            (Some(resolved), true) => format!("→ {resolved}"),
            (Some(resolved), false) => format!("{} → {resolved}", self.requested),
            (None, _) => self.requested.clone(),
        };
        for (on, mark) in [
            (self.repeated, "(*)"),
            (self.constraint, "(c)"),
            (self.unresolved, "(n)"),
            (self.failed, "FAILED"),
        ] {
            if on {
                if !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(mark);
            }
        }
        out
    }

    /// Whether its name or one of its versions holds `query` (lower case).
    pub fn matches(&self, query: &str) -> bool {
        self.name.to_lowercase().contains(query)
            || self.requested.to_lowercase().contains(query)
            || self
                .resolved
                .as_deref()
                .is_some_and(|r| r.to_lowercase().contains(query))
    }

    /// Whether it is shown with this filter: it matches, or one of those it brings does.
    pub fn kept(&self, query: &str) -> bool {
        query.is_empty() || self.matches(query) || self.children.iter().any(|c| c.kept(query))
    }
}

/// A configuration of the report and its dependencies.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Configuration {
    pub name: String,
    pub description: String,
    /// `(n)` after its description: it only declares, Gradle does not resolve it.
    pub declared_only: bool,
    pub dependencies: Vec<Dependency>,
}

impl Configuration {
    pub fn kept(&self, query: &str) -> bool {
        query.is_empty()
            || self.name.to_lowercase().contains(query)
            || self.dependencies.iter().any(|d| d.kept(query))
    }
}

/// One line of the tree of the report: `+--- `, `\--- `, after `|    ` or `     ` for each
/// level above. Returns (depth, entry).
fn tree_line(line: &str) -> Option<(usize, &str)> {
    let at = line.find("+--- ").or_else(|| line.find("\\--- "))?;
    let prefix = &line[..at];
    if !prefix.chars().all(|c| c == '|' || c == ' ') || !prefix.len().is_multiple_of(5) {
        return None;
    }
    Some((prefix.len() / 5, &line[at + 5..]))
}

/// A dependency from an entry of the tree: `org.a:b:1.0 -> 2.0 (*)`.
pub fn parse_entry(entry: &str) -> Dependency {
    let mut dependency = Dependency::default();
    let mut text = entry.trim();
    loop {
        if let Some(rest) = text.strip_suffix("(*)") {
            dependency.repeated = true;
            text = rest.trim_end();
        } else if let Some(rest) = text.strip_suffix("(c)") {
            dependency.constraint = true;
            text = rest.trim_end();
        } else if let Some(rest) = text.strip_suffix("(n)") {
            dependency.unresolved = true;
            text = rest.trim_end();
        } else if let Some(rest) = text.strip_suffix("FAILED") {
            dependency.failed = true;
            text = rest.trim_end();
        } else {
            break;
        }
    }
    let (asked, resolved) = match text.split_once(" -> ") {
        Some((asked, resolved)) => (asked.trim(), Some(resolved.trim().to_string())),
        None => (text, None),
    };
    dependency.resolved = resolved;
    if asked.starts_with("project ") {
        dependency.name = asked.to_string();
        return dependency;
    }
    let mut parts = asked.splitn(3, ':');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(group), Some(artifact), version) => {
            dependency.name = format!("{group}:{artifact}");
            dependency.requested = version.unwrap_or("").to_string();
        }
        _ => dependency.name = asked.to_string(),
    }
    dependency
}

/// The heading of a configuration: `compileClasspath - Compile classpath for source set 'main'.`
fn heading(line: &str) -> Option<Configuration> {
    let (name, description) = match line.split_once(" - ") {
        Some((name, description)) => (name, description.trim()),
        None => (line, ""),
    };
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '$'))
        && name.chars().next().is_some_and(char::is_alphabetic)
        && !name.chars().all(|c| c == '-');
    if !valid {
        return None;
    }
    let (description, declared_only) = match description.strip_suffix("(n)") {
        Some(rest) => (rest.trim_end(), true),
        None => (description, false),
    };
    Some(Configuration {
        name: name.to_string(),
        description: description.to_string(),
        declared_only,
        dependencies: Vec::new(),
    })
}

/// The configurations of the report of `gradle dependencies`, in its order.
pub fn parse(output: &str) -> Vec<Configuration> {
    let mut out: Vec<Configuration> = Vec::new();
    // The configuration being read, and the chain of the last dependency at each depth.
    let mut current: Option<Configuration> = None;
    let mut chain: Vec<usize> = Vec::new();
    for raw in output.lines() {
        let line = raw.trim_end();
        if let Some(configuration) = current.as_mut()
            && let Some((depth, entry)) = tree_line(line)
        {
            let dependency = parse_entry(entry);
            chain.truncate(depth);
            // A line deeper than the one above it (which the report never writes) goes under
            // the last one.
            let mut list = &mut configuration.dependencies;
            for &index in &chain {
                list = &mut list[index].children;
            }
            list.push(dependency);
            chain.push(list.len() - 1);
            continue;
        }
        if line.is_empty() {
            continue;
        }
        if line.starts_with(' ') || line.starts_with('(') || line.starts_with('>') {
            continue;
        }
        if line == "No dependencies" {
            continue;
        }
        if let Some(configuration) = heading(line) {
            out.extend(current.take());
            chain.clear();
            current = Some(configuration);
        }
    }
    out.extend(current);
    out
}

/// Asks Gradle for the report of a project.
pub fn load(root: &Path, project: &str, offline: bool) -> Result<Vec<Configuration>, String> {
    let program = background_program(root).ok_or_else(|| tr!("gradle.not_found").to_string())?;
    let mut command = std::process::Command::new(program);
    command
        .args([
            task_path(project, "dependencies").as_str(),
            "--console=plain",
            "-q",
        ])
        .current_dir(root)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if offline {
        command.arg("--offline");
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let shown: Vec<&str> = error
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(4)
            .collect();
        return Err(shown.join(" "));
    }
    Ok(parse(&String::from_utf8_lossy(&output.stdout)))
}

/// The report of a project, from its first opening.
pub enum State {
    Loading(JoinHandle<Result<Vec<Configuration>, String>>),
    Loaded(Vec<Configuration>),
    Failed(String),
}

impl GradlePlugin {
    /// Asks Gradle for the report of a project, unless it is there or on its way.
    pub(super) fn load_dependencies(&mut self, project: &str) {
        if self.dependencies.contains_key(project) {
            return;
        }
        let root = self.root.clone();
        let path = project.to_string();
        let offline = self.offline;
        self.dependencies.insert(
            project.to_string(),
            State::Loading(thread::spawn(move || load(&root, &path, offline))),
        );
    }

    /// Takes the reports Gradle has finished. Returns whether one is still on its way.
    pub(super) fn poll_dependencies(&mut self) -> bool {
        let mut waiting = false;
        for state in self.dependencies.values_mut() {
            let State::Loading(handle) = state else {
                continue;
            };
            if !handle.is_finished() {
                waiting = true;
                continue;
            }
            let State::Loading(handle) = std::mem::replace(state, State::Failed(String::new()))
            else {
                continue;
            };
            *state = match handle.join().unwrap_or_else(|_| Err(String::new())) {
                Ok(configurations) => State::Loaded(configurations),
                Err(e) => State::Failed(e),
            };
        }
        waiting
    }

    /// The Dependencies node of a project, under its tasks.
    pub(super) fn dependencies_node(&mut self, ui: &mut egui::Ui, project: &str) {
        let t = ui::theme(ui.ctx());
        let key = format!("{project}#deps");
        let query = self.filter.trim().to_lowercase();
        let count = match self.dependencies.get(project) {
            Some(State::Loaded(configurations)) => configurations
                .iter()
                .filter(|c| !c.dependencies.is_empty() && c.kept(&query))
                .count()
                .to_string(),
            _ => String::new(),
        };
        let (response, open) =
            self.node(ui, &key, 1, None, tr!("gradle.dependencies"), &count, true);
        response.context_menu(|ui| {
            ui::menu_begin(ui);
            if ui::menu_item(
                ui,
                Some("refresh"),
                tr!("gradle.reload_dependencies"),
                None,
                false,
            )
            .clicked()
            {
                self.dependencies.remove(project);
                self.load_dependencies(project);
                ui.close();
            }
        });
        if !open {
            return;
        }
        self.load_dependencies(project);
        let indent = 8.0 + 2.0 * 16.0;
        let configurations = match self.dependencies.get(project) {
            Some(State::Loaded(configurations)) => configurations.clone(),
            Some(State::Failed(error)) => {
                let text = if error.is_empty() {
                    tr!("gradle.dependencies_failed").to_string()
                } else {
                    trf!("gradle.cannot_load_dependencies", e = error)
                };
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    ui.add(
                        egui::Label::new(egui::RichText::new(text).small().color(t.error)).wrap(),
                    );
                });
                return;
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.add_space(indent);
                    ui.add(egui::Spinner::new().size(12.0));
                    ui.label(
                        egui::RichText::new(tr!("gradle.loading_dependencies"))
                            .small()
                            .color(t.text_secondary),
                    );
                });
                return;
            }
        };
        let shown: Vec<&Configuration> = configurations
            .iter()
            .filter(|c| !c.dependencies.is_empty() && c.kept(&query))
            .collect();
        if shown.is_empty() {
            ui.horizontal(|ui| {
                ui.add_space(indent);
                let text = if query.is_empty() {
                    tr!("gradle.no_dependencies")
                } else {
                    tr!("gradle.no_dependency_matches")
                };
                ui.label(egui::RichText::new(text).small().color(t.text_secondary));
            });
            return;
        }
        for configuration in shown {
            let config_key = format!("{key}#{}", configuration.name);
            // The configuration matches the filter by its name: all its dependencies are shown.
            let query = if configuration.name.to_lowercase().contains(&query) {
                String::new()
            } else {
                query.clone()
            };
            let count = configuration
                .dependencies
                .iter()
                .filter(|d| d.kept(&query))
                .count()
                .to_string();
            let (response, open) = self.node_open(
                ui,
                &config_key,
                2,
                &configuration.name,
                &count,
                !query.is_empty(),
            );
            if !configuration.description.is_empty() {
                response.on_hover_text(&configuration.description);
            }
            if open {
                self.dependency_rows(ui, &config_key, 3, &configuration.dependencies, &query);
            }
        }
    }

    fn dependency_rows(
        &mut self,
        ui: &mut egui::Ui,
        parent: &str,
        depth: usize,
        dependencies: &[Dependency],
        query: &str,
    ) {
        for (index, dependency) in dependencies.iter().enumerate() {
            if !dependency.kept(query) {
                continue;
            }
            let key = format!("{parent}#{index}");
            let branch = !dependency.children.is_empty();
            // Under a dependency that matches, all it brings is shown.
            let below = if dependency.matches(query) { "" } else { query };
            let filtering = !below.is_empty();
            let (response, open) = if branch {
                self.node_open(
                    ui,
                    &key,
                    depth,
                    &dependency.name,
                    &dependency.detail(),
                    filtering,
                )
            } else {
                self.dependency_leaf(ui, &key, depth, dependency)
            };
            let response = if dependency.failed {
                response.on_hover_text(tr!("gradle.dependency_failed"))
            } else if dependency.repeated {
                response.on_hover_text(tr!("gradle.dependency_repeated"))
            } else if dependency.constraint {
                response.on_hover_text(tr!("gradle.dependency_constraint"))
            } else if dependency.unresolved {
                response.on_hover_text(tr!("gradle.dependency_unresolved"))
            } else {
                response
            };
            let coordinates = match dependency.version() {
                "" => dependency.name.clone(),
                version => format!("{}:{version}", dependency.name),
            };
            response.context_menu(|ui| {
                ui::menu_begin(ui);
                if ui::menu_item(
                    ui,
                    Some("copy"),
                    tr!("gradle.copy_coordinates"),
                    None,
                    false,
                )
                .clicked()
                {
                    ui.ctx().copy_text(coordinates.clone());
                    ui.close();
                }
            });
            if open {
                self.dependency_rows(ui, &key, depth + 1, &dependency.children, below);
            }
        }
    }

    /// A branch of the dependencies: open when the user opened it, or when the filter looks
    /// for something below it.
    fn node_open(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        depth: usize,
        label: &str,
        detail: &str,
        filtering: bool,
    ) -> (egui::Response, bool) {
        let (response, open) = self.node(ui, key, depth, None, label, detail, true);
        (response, open || filtering)
    }

    /// A dependency that brings nothing: its name, and its marks in the color of an error when
    /// Gradle could not find it.
    fn dependency_leaf(
        &mut self,
        ui: &mut egui::Ui,
        key: &str,
        depth: usize,
        dependency: &Dependency,
    ) -> (egui::Response, bool) {
        if !dependency.failed {
            return self.node(
                ui,
                key,
                depth,
                None,
                &dependency.name,
                &dependency.detail(),
                false,
            );
        }
        let t = ui::theme(ui.ctx());
        let (rect, response) = ui::row(ui, self.selected.as_deref() == Some(key));
        let x = rect.left() + 8.0 + depth as f32 * 16.0 + 16.0;
        let end = ui::paint_text(
            ui,
            rect,
            x,
            &dependency.name,
            t.error,
            FontId::proportional(13.0),
        );
        ui::paint_text(
            ui,
            rect,
            end + 8.0,
            &dependency.detail(),
            t.error,
            FontId::proportional(12.0),
        );
        if response.clicked() {
            self.selected = Some(key.to_string());
        }
        (response, false)
    }
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/gradle/dependencies/tests.rs"]
mod tests;
