//! C# support: structure, errors, completion, navigation, hover, rename and Reformat Code, and
//! the projects of .NET run with `dotnet run`.
//!
//! The language server (`server`: `csharp-ls`, else OmniSharp) knows the solution as .NET builds
//! it. Until it runs, or without it, the IDE reads the file itself (`analysis`). The tests run
//! with `dotnet test` (`features::testing`).

pub(crate) mod analysis;
mod server;

use crate::languages::{
    Completion, Diagnostic, Location, Symbol,
    lsp::{
        Launch,
        provider::{Control, Language, LspProvider, with_control},
    },
};
use crate::plugins::builtin::{BuiltinPlugin, Command, Host};
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

pub struct CSharpLanguage;

impl Language for CSharpLanguage {
    fn handles(&self, language: &str) -> bool {
        language == "cs"
    }
    fn name(&self) -> &'static str {
        "C#"
    }
    fn language_id(&self) -> &'static str {
        "csharp"
    }
    fn server_name(&self) -> &'static str {
        "csharp-ls"
    }
    fn find_server(&self, root: &Path) -> Option<Launch> {
        server::launch(root)
    }
    fn control(&self) -> &'static Mutex<Control> {
        &server::CONTROL
    }
    fn needs_server(&self) -> String {
        tr!("csharp.needs_server").into()
    }
    fn installing(&self) -> &'static str {
        tr!("csharp.installing_server")
    }
    fn syntax_errors(&self, text: &str) -> Vec<Diagnostic> {
        analysis::syntax_errors(text)
    }
    fn symbols(&self, text: &str) -> Vec<Symbol> {
        analysis::symbols(text)
    }
    fn highlights(&self, text: &str, offset: usize) -> Vec<Range<usize>> {
        analysis::highlights(text, offset)
    }
    fn definition(&self, text: &str, offset: usize) -> Vec<Location> {
        analysis::definition(text, offset)
    }
    fn complete(&self, text: &str, offset: usize, explicit: bool) -> Option<Completion> {
        analysis::complete(text, offset, explicit)
    }
}

pub type CSharp = LspProvider<CSharpLanguage>;

pub fn provider(root: &Path, repaint: Arc<dyn Fn() + Send + Sync>) -> CSharp {
    LspProvider::new(CSharpLanguage, root, repaint)
}

/// The solution of the root, when it has one and only one.
pub fn server_solution(root: &Path) -> Option<PathBuf> {
    server::solution(root)
}

fn is_project(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csproj"))
}

/// The `.csproj` files of a folder, sorted.
fn projects_in(dir: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_project(p))
        .collect();
    found.sort();
    found
}

/// The project of a file: the nearest `.csproj` above it, in the project.
pub fn project_of(file: &Path, root: &Path) -> Option<PathBuf> {
    file.ancestors()
        .take_while(|d| d.starts_with(root))
        .find_map(|d| projects_in(d).into_iter().next())
}

/// The projects of a folder and of its subfolders, a few levels down, without the build output.
pub fn projects(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        out.extend(projects_in(dir));
        if depth == 0 || out.len() > 50 {
            return;
        }
        let mut dirs: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .filter(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                !name.starts_with('.') && !matches!(name, "bin" | "obj" | "node_modules")
            })
            .collect();
        dirs.sort();
        for sub in dirs {
            walk(&sub, depth - 1, out);
        }
    }
    let mut out = Vec::new();
    walk(root, 3, &mut out);
    out
}

/// Whether a project makes a program (`<OutputType>Exe</OutputType>`, a web project) rather than
/// a library or tests.
pub fn runnable(project: &Path) -> bool {
    let text = std::fs::read_to_string(project).unwrap_or_default();
    let lower = text.to_ascii_lowercase();
    (lower.contains("<outputtype>exe</outputtype>") || lower.contains("microsoft.net.sdk.web"))
        && !lower.contains("<istestproject>true</istestproject>")
}

/// The name of a run of `dotnet run` for a project, and the arguments.
pub fn run_arguments(project: &Path, root: &Path) -> (String, Vec<String>) {
    let relative = project
        .strip_prefix(root)
        .unwrap_or(project)
        .to_string_lossy()
        .replace('\\', "/");
    let name = project
        .file_stem()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    (
        format!("dotnet run {name}"),
        vec!["run".into(), "--project".into(), relative],
    )
}

/// Runs a project with `dotnet run`, as a run configuration.
pub fn run_project(project: &Path, host: &mut dyn Host) {
    if !host.save_files() {
        return;
    }
    let root = crate::project::simplify(host.root());
    let project = crate::project::simplify(project);
    let (name, args) = run_arguments(&project, &root);
    let line = crate::plugins::command_in(&root, &root, "dotnet", &args);
    host.run_configuration(name, line);
}

/// The coloring of `.csx` as C#, and the commands of its server and of .NET.
#[derive(Default)]
pub struct CSharpPlugin;

impl BuiltinPlugin for CSharpPlugin {
    fn language(&self) -> bool {
        true
    }
    fn file_extensions(&self) -> &'static [&'static str] {
        &["cs", "csx"]
    }
    fn id(&self) -> &'static str {
        "csharp"
    }
    fn name(&self) -> &'static str {
        tr!("plugin.csharp.name")
    }
    fn description(&self) -> &'static str {
        tr!("plugin.csharp.summary")
    }
    fn icon(&self) -> &'static str {
        crate::plugins::builtin::card_icon("csharp")
    }

    fn update(&mut self, _ctx: &eframe::egui::Context, host: &mut dyn Host) {
        for (text, error) in with_control(&server::CONTROL, |c| std::mem::take(&mut c.messages)) {
            host.balloon("C#", text, error);
        }
    }

    fn file_saved(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e == "cs" || e == "csx") {
            with_control(&server::CONTROL, |c| c.saved.push(path.to_path_buf()));
        }
    }

    fn commands(&self) -> Vec<Command> {
        [
            ("csharp.install", tr!("csharp.command_install")),
            ("csharp.restart", tr!("csharp.command_restart")),
            ("csharp.run", tr!("csharp.command_run")),
        ]
        .into_iter()
        .map(|(id, label)| Command {
            id,
            label: label.into(),
        })
        .collect()
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "csharp.install" => {
                host.notify(tr!("csharp.installing_server").into());
                server::install();
            }
            "csharp.restart" => with_control(&server::CONTROL, |c| c.restart_requested = true),
            "csharp.run" => {
                let root = host.root().to_path_buf();
                let near = host.active_file().and_then(|f| project_of(&f, &root));
                let project = near
                    .filter(|p| runnable(p))
                    .or_else(|| projects(&root).into_iter().find(|p| runnable(p)));
                match project {
                    Some(project) => run_project(&project, host),
                    None => host.balloon("C#", tr!("csharp.no_project").into(), true),
                }
            }
            _ => {}
        }
    }

    fn file_commands(&self, path: &Path) -> Vec<Command> {
        if !is_project(path) {
            return Vec::new();
        }
        vec![Command {
            id: "csharp.run_project",
            label: tr!("csharp.run_project").into(),
        }]
    }

    fn run_file_command(&mut self, id: &str, path: &Path, host: &mut dyn Host) {
        if id == "csharp.run_project" {
            run_project(path, host);
        }
    }
}

#[cfg(test)]
#[path = "../../../test/languages/csharp/mod/tests.rs"]
mod tests;
