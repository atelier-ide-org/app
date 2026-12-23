//! C and C++ support: syntax errors, structure, completion, navigation, hover, rename, quick
//! fixes, inlay hints and Reformat Code; the program of a file built and run (`build`).
//!
//! clangd (`server`) knows the project as the compiler does, from its `compile_commands.json`:
//! the types, the headers, clang-tidy's checks, and formats with clang-format. Until it runs, or
//! without it, the analysis of the file with tree-sitter (`analysis`) gives the syntax errors,
//! the structure, the names of the file and where they are declared.

pub(crate) mod analysis;
pub mod build;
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
    path::Path,
    sync::{Arc, Mutex},
};

/// The extensions of C and C++ files.
pub const EXTENSIONS: &[&str] = &["c", "h", "cpp", "hpp", "cc", "cxx", "hh", "hxx"];

pub struct CppLanguage;

impl Language for CppLanguage {
    fn handles(&self, language: &str) -> bool {
        matches!(language, "c" | "cpp")
    }
    fn name(&self) -> &'static str {
        "C/C++"
    }
    fn language_id(&self) -> &'static str {
        "cpp"
    }
    fn language_id_for(&self, language: &str) -> &'static str {
        if language == "c" { "c" } else { "cpp" }
    }
    fn server_name(&self) -> &'static str {
        "clangd"
    }
    fn find_server(&self, root: &Path) -> Option<Launch> {
        let program = server::find_tool("clangd")?;
        server::hint_compile_commands(root);
        Some(server::launch(program))
    }
    fn control(&self) -> &'static Mutex<Control> {
        &server::CONTROL
    }
    fn needs_server(&self) -> String {
        tr!("cpp.needs_server").into()
    }
    fn installing(&self) -> &'static str {
        tr!("cpp.installing_server")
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
        &['.', '>', ':']
    }
    /// clang-format directly, when clangd does not run.
    fn format_local(&self, text: &str, path: Option<&Path>) -> Result<String, String> {
        server::clang_format(text, path)
    }
}

pub type Cpp = LspProvider<CppLanguage>;

pub fn provider(root: &Path, repaint: Arc<dyn Fn() + Send + Sync>) -> Cpp {
    LspProvider::new(CppLanguage, root, repaint)
}

/// Runs the program of a C or C++ file in a run console: built as its project builds (CMake,
/// make, Meson), else compiled alone (`build`).
pub fn run_program(file: &Path, host: &mut dyn Host) {
    if !host.save_files() {
        return;
    }
    let root = crate::project::simplify(host.root());
    let file = crate::project::simplify(file);
    match build::plan(&file, &root) {
        Ok(build) => {
            let name = (file.file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            host.run_configuration(name, build::run_line(&build, &root, cfg!(windows)));
        }
        Err(error) => host.balloon("C/C++", error, true),
    }
}

/// The commands of C/C++ support in Search Everywhere, and the files saved for clangd.
#[derive(Default)]
pub struct CppPlugin;

impl BuiltinPlugin for CppPlugin {
    fn language(&self) -> bool {
        true
    }
    fn file_extensions(&self) -> &'static [&'static str] {
        EXTENSIONS
    }
    fn id(&self) -> &'static str {
        "cpp"
    }
    fn languages(&self) -> &'static [&'static str] {
        &["c", "cpp"]
    }
    fn name(&self) -> &'static str {
        tr!("plugin.cpp.name")
    }
    fn description(&self) -> &'static str {
        tr!("plugin.cpp.summary")
    }
    fn icon(&self) -> &'static str {
        crate::plugins::builtin::card_icon("cpp")
    }

    fn update(&mut self, _ctx: &eframe::egui::Context, host: &mut dyn Host) {
        for (text, error) in with_control(&server::CONTROL, |c| std::mem::take(&mut c.messages)) {
            host.balloon("C/C++", text, error);
        }
    }

    fn file_saved(&mut self, path: &Path) {
        let ours = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
        if ours {
            with_control(&server::CONTROL, |c| c.saved.push(path.to_path_buf()));
        }
    }

    fn commands(&self) -> Vec<Command> {
        [
            ("cpp.install", tr!("cpp.command_install")),
            ("cpp.restart", tr!("cpp.command_restart")),
            ("cpp.cmake", tr!("cpp.command_cmake")),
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
            "cpp.install" => {
                if server::find_tool("clangd").is_some() {
                    with_control(&server::CONTROL, |c| c.restart_requested = true);
                    return;
                }
                host.notify(tr!("cpp.installing_server").into());
                server::install();
            }
            "cpp.restart" => with_control(&server::CONTROL, |c| c.restart_requested = true),
            "cpp.cmake" => {
                let root = host.root().to_path_buf();
                if !root.join("CMakeLists.txt").is_file() {
                    host.notify(tr!("cpp.no_cmake").into());
                    return;
                }
                let args = server::cmake_args();
                let line = crate::plugins::command_in(&root, &root, "cmake", &args);
                host.run_configuration("cmake compile_commands.json".into(), line);
            }
            _ => {}
        }
    }
}

#[cfg(test)]
#[path = "../../../test/languages/cpp/tests.rs"]
mod tests;
