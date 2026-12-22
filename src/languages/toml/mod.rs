//! TOML support beyond its coloring and Reformat Code (the YAML plugin): the errors, completion
//! and hover of taplo (`server`), which checks `Cargo.toml`, `pyproject.toml`,
//! `rust-toolchain.toml` and `.cargo/config.toml` against their schemas. Without it, the IDE finds
//! the syntax errors itself and completes the keys of a `Cargo.toml` (`cargo`).

pub mod cargo;
mod server;

use crate::languages::{
    Completion, Diagnostic, Location, Severity, Symbol,
    lsp::{
        Client, Launch,
        provider::{Control, Language, LspProvider, with_control},
    },
};
use std::{
    ops::Range,
    path::Path,
    sync::{Arc, Mutex},
};

pub struct TomlLanguage;

/// The syntax error of a TOML text, when it has one.
pub fn syntax_errors(text: &str) -> Vec<Diagnostic> {
    match text.parse::<toml_edit::DocumentMut>() {
        Ok(_) => Vec::new(),
        Err(error) => {
            let range = error.span().unwrap_or(0..0);
            let message = error.message().trim().to_string();
            vec![Diagnostic {
                range: range.start.min(text.len())..range.end.min(text.len()),
                severity: Severity::Error,
                message,
                source: "toml".into(),
            }]
        }
    }
}

impl Language for TomlLanguage {
    fn handles(&self, language: &str) -> bool {
        language == "toml"
    }
    fn name(&self) -> &'static str {
        "TOML"
    }
    fn language_id(&self) -> &'static str {
        "toml"
    }
    fn server_name(&self) -> &'static str {
        "taplo"
    }
    fn find_server(&self, _root: &Path) -> Option<Launch> {
        server::launch()
    }
    fn start_server(
        &self,
        root: &Path,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> Option<Result<Arc<Client>, String>> {
        server::start(root, repaint)
    }
    fn control(&self) -> &'static Mutex<Control> {
        &server::CONTROL
    }
    fn needs_server(&self) -> String {
        tr!("toml.needs_server").into()
    }
    fn installing(&self) -> &'static str {
        tr!("toml.installing_server")
    }
    /// The IDE's formatter keeps the comments and the layout: the YAML plugin's.
    fn formats_itself(&self) -> bool {
        true
    }
    fn format_local(&self, text: &str, _path: Option<&Path>) -> Result<String, String> {
        crate::plugins::builtins::yaml::toml(text)
    }
    fn syntax_errors(&self, text: &str) -> Vec<Diagnostic> {
        syntax_errors(text)
    }
    fn symbols(&self, _text: &str) -> Vec<Symbol> {
        Vec::new()
    }
    fn highlights(&self, _text: &str, _offset: usize) -> Vec<Range<usize>> {
        Vec::new()
    }
    fn definition(&self, _text: &str, _offset: usize) -> Vec<Location> {
        Vec::new()
    }
    fn complete(&self, text: &str, offset: usize, explicit: bool) -> Option<Completion> {
        cargo::complete(text, offset, explicit)
    }
    fn word_start(&self, text: &str, offset: usize) -> usize {
        cargo::word_start(text, offset)
    }
    fn triggers(&self) -> &'static [char] {
        &['.', '[', '"', '=']
    }
}

pub type Toml = LspProvider<TomlLanguage>;

pub fn provider(root: &Path, repaint: Arc<dyn Fn() + Send + Sync>) -> Toml {
    LspProvider::new(TomlLanguage, root, repaint)
}

/// The commands of taplo, for the YAML / TOML plugin.
pub fn commands() -> [(&'static str, &'static str); 2] {
    [
        ("toml.install", tr!("toml.command_install")),
        ("toml.restart", tr!("toml.command_restart")),
    ]
}

/// Runs a command of [`commands`]; false when it is not one.
pub fn run_command(id: &str, notify: &mut dyn FnMut(String)) -> bool {
    match id {
        "toml.install" => {
            notify(tr!("toml.installing_server").into());
            server::install();
        }
        "toml.restart" => with_control(&server::CONTROL, |c| c.restart_requested = true),
        _ => return false,
    }
    true
}

/// What taplo told the user since the last call: (text, is an error).
pub fn messages() -> Vec<(String, bool)> {
    with_control(&server::CONTROL, |c| std::mem::take(&mut c.messages))
}

/// A TOML file was saved: the server checks it again.
pub fn saved(path: &Path) {
    with_control(&server::CONTROL, |c| c.saved.push(path.to_path_buf()));
}

#[cfg(test)]
#[path = "../../../test/languages/toml/tests.rs"]
mod tests;
