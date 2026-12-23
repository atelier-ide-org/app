//! Kotlin support: coloring, structure, errors, completion, navigation, hover, rename and
//! Reformat Code.
//!
//! The language server (`server`: JetBrains' `kotlin-lsp`, else fwcd's `kotlin-language-server`)
//! knows the project as Gradle builds it. Until it runs, or without it, the IDE reads the file
//! itself (`analysis`): the brackets left open, the declarations, the names of the file.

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
    path::Path,
    sync::{Arc, Mutex},
};

/// The coloring of Kotlin, which syntect does not have.
pub const SYNTAX: &str = include_str!("kotlin.sublime-syntax");

pub struct KotlinLanguage;

impl Language for KotlinLanguage {
    fn handles(&self, language: &str) -> bool {
        language == "kt"
    }
    fn name(&self) -> &'static str {
        "Kotlin"
    }
    fn language_id(&self) -> &'static str {
        "kotlin"
    }
    fn server_name(&self) -> &'static str {
        "kotlin-language-server"
    }
    fn find_server(&self, root: &Path) -> Option<Launch> {
        server::launch(root)
    }
    fn control(&self) -> &'static Mutex<Control> {
        &server::CONTROL
    }
    fn needs_server(&self) -> String {
        tr!("kotlin.needs_server").into()
    }
    fn installing(&self) -> &'static str {
        tr!("kotlin.installing_server")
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
    fn triggers(&self) -> &'static [char] {
        &['.', ':']
    }
}

pub type Kotlin = LspProvider<KotlinLanguage>;

pub fn provider(root: &Path, repaint: Arc<dyn Fn() + Send + Sync>) -> Kotlin {
    LspProvider::new(KotlinLanguage, root, repaint)
}

/// The coloring of Kotlin and the commands of its server in Search Everywhere.
#[derive(Default)]
pub struct KotlinPlugin;

impl BuiltinPlugin for KotlinPlugin {
    fn language(&self) -> bool {
        true
    }
    fn file_extensions(&self) -> &'static [&'static str] {
        &["kt", "kts"]
    }
    fn id(&self) -> &'static str {
        "kotlin"
    }
    fn languages(&self) -> &'static [&'static str] {
        &["kt"]
    }
    fn name(&self) -> &'static str {
        tr!("plugin.kotlin.name")
    }
    fn description(&self) -> &'static str {
        tr!("plugin.kotlin.summary")
    }
    fn icon(&self) -> &'static str {
        crate::plugins::builtin::card_icon("kotlin")
    }

    fn update(&mut self, _ctx: &eframe::egui::Context, host: &mut dyn Host) {
        for (text, error) in with_control(&server::CONTROL, |c| std::mem::take(&mut c.messages)) {
            host.balloon("Kotlin", text, error);
        }
    }

    fn file_saved(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e == "kt" || e == "kts") {
            with_control(&server::CONTROL, |c| c.saved.push(path.to_path_buf()));
        }
    }

    fn commands(&self) -> Vec<Command> {
        [
            ("kotlin.install", tr!("kotlin.command_install")),
            ("kotlin.restart", tr!("kotlin.command_restart")),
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
            "kotlin.install" => {
                host.notify(tr!("kotlin.installing_server").into());
                server::install();
            }
            "kotlin.restart" => with_control(&server::CONTROL, |c| c.restart_requested = true),
            _ => {}
        }
    }
}
