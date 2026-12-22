//! Go support: syntax errors, structure, completion, navigation, hover, rename, quick fixes,
//! inlay hints and Reformat Code.
//!
//! gopls (`server`) knows the module as the compiler does: the types, the packages and their
//! dependencies, the analyses of `go vet` and staticcheck. Until it runs, or without it, the
//! analysis of the file with tree-sitter (`analysis`) gives the syntax errors, the structure,
//! the names of the file and where they are declared, and gofmt formats.

pub(crate) mod analysis;
pub(crate) mod server;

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

pub struct GoLanguage;

impl Language for GoLanguage {
    fn handles(&self, language: &str) -> bool {
        language == "go"
    }
    fn name(&self) -> &'static str {
        "Go"
    }
    fn language_id(&self) -> &'static str {
        "go"
    }
    fn server_name(&self) -> &'static str {
        "gopls"
    }
    fn find_server(&self, _root: &Path) -> Option<Launch> {
        server::find_tool("gopls").map(server::launch)
    }
    fn control(&self) -> &'static Mutex<Control> {
        &server::CONTROL
    }
    fn needs_server(&self) -> String {
        tr!("go.needs_server").into()
    }
    fn installing(&self) -> &'static str {
        tr!("go.installing_server")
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
    fn word_start(&self, text: &str, offset: usize) -> usize {
        analysis::word_start(text, offset)
    }
    fn triggers(&self) -> &'static [char] {
        &['.']
    }
    /// gofmt directly, when gopls does not run.
    fn format_local(&self, text: &str, _path: Option<&Path>) -> Result<String, String> {
        server::gofmt(text)
    }
    /// Go is indented with tabs; gofmt decides, this is only what the server is told.
    fn tab_size(&self) -> usize {
        8
    }
}

pub type Go = LspProvider<GoLanguage>;

pub fn provider(root: &Path, repaint: Arc<dyn Fn() + Send + Sync>) -> Go {
    LspProvider::new(GoLanguage, root, repaint)
}

/// The folder of the module of `file`: the closest one above it with a `go.mod`, up to `root`.
pub fn module_dir(file: &Path, root: &Path) -> Option<PathBuf> {
    file.ancestors()
        .take_while(|d| d.starts_with(root))
        .find(|d| d.join("go.mod").is_file())
        .map(Path::to_path_buf)
}

/// The modules of a project: its root, else the folders a few levels down with a `go.mod`.
pub fn modules(root: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        if out.len() >= 20 {
            return;
        }
        if dir.join("go.mod").is_file() {
            out.push(dir.to_path_buf());
            return;
        }
        if depth == 0 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .filter(|p| {
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
                !name.starts_with('.') && !matches!(name, "vendor" | "node_modules" | "testdata")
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

/// The path of the module a `go.mod` declares: `module example.com/app`.
pub fn module_path(go_mod: &str) -> Option<&str> {
    go_mod.lines().find_map(|line| {
        let rest = line.trim().strip_prefix("module")?;
        rest.starts_with(char::is_whitespace)
            .then(|| rest.trim().trim_matches('"'))
            .filter(|p| !p.is_empty())
    })
}

/// The commands of the go tool the plugin offers: id, label, arguments.
fn go_commands() -> [(&'static str, &'static str, &'static [&'static str]); 6] {
    [
        ("go.run", tr!("go.command_run"), &["run", "."]),
        ("go.test", tr!("go.command_test"), &["test", "./..."]),
        ("go.build", tr!("go.command_build"), &["build", "./..."]),
        ("go.vet", tr!("go.command_vet"), &["vet", "./..."]),
        ("go.tidy", tr!("go.command_tidy"), &["mod", "tidy"]),
        (
            "go.generate",
            tr!("go.command_generate"),
            &["generate", "./..."],
        ),
    ]
}

/// The commands of Go support in Search Everywhere, and the files saved for gopls.
#[derive(Default)]
pub struct GoPlugin;

impl BuiltinPlugin for GoPlugin {
    fn language(&self) -> bool {
        true
    }
    fn file_extensions(&self) -> &'static [&'static str] {
        &["go"]
    }
    fn id(&self) -> &'static str {
        "go"
    }
    fn languages(&self) -> &'static [&'static str] {
        &["go"]
    }
    fn name(&self) -> &'static str {
        tr!("plugin.go.name")
    }
    fn description(&self) -> &'static str {
        tr!("plugin.go.summary")
    }
    fn icon(&self) -> &'static str {
        crate::plugins::builtin::card_icon("go")
    }

    fn update(&mut self, _ctx: &eframe::egui::Context, host: &mut dyn Host) {
        for (text, error) in with_control(&server::CONTROL, |c| std::mem::take(&mut c.messages)) {
            host.balloon("Go", text, error);
        }
    }

    fn file_saved(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e == "go") {
            with_control(&server::CONTROL, |c| c.saved.push(path.to_path_buf()));
        }
    }

    fn commands(&self) -> Vec<Command> {
        let mut out = vec![
            Command {
                id: "go.install",
                label: tr!("go.command_install").into(),
            },
            Command {
                id: "go.restart",
                label: tr!("go.command_restart").into(),
            },
        ];
        out.extend(go_commands().into_iter().map(|(id, label, _)| Command {
            id,
            label: label.into(),
        }));
        out
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "go.install" => {
                host.notify(tr!("go.installing_server").into());
                server::install();
            }
            "go.restart" => with_control(&server::CONTROL, |c| c.restart_requested = true),
            _ => {
                let Some((_, _, args)) = go_commands().into_iter().find(|(c, _, _)| *c == id)
                else {
                    return;
                };
                let root = host.root().to_path_buf();
                // The module of the active file, else the first of the project.
                let dir = host
                    .active_file()
                    .and_then(|f| module_dir(&f, &root))
                    .or_else(|| modules(&root).into_iter().next());
                let Some(dir) = dir else {
                    host.notify(tr!("go.no_module").into());
                    return;
                };
                let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
                let line = crate::plugins::command_in(&dir, &root, "go", &args);
                host.run_configuration(format!("go {}", args.join(" ")), line);
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../test/languages/go/mod/tests.rs"]
mod tests;
