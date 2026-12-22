//! Built-in plugins: compiled into the IDE, available in every project, enabled by default and
//! switchable in the Plugins window.
//!
//! External plugins (`external.rs`) are JSON manifests stored in a project that run shell
//! commands, or bring a dynamic library (`native.rs`) whose plugin then takes part as a built-in
//! one, through a narrower interface (`atelier-plugin-api`). A built-in plugin extends the interface itself through the hooks of
//! [`BuiltinPlugin`]: tool windows, toolbar and status bar widgets, editor gutter, project tree
//! colors, shortcuts and palette commands. It talks back to the IDE through [`Host`].

use eframe::egui::{self, Color32};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dock {
    /// Shares the left side with the project view, one tool window at a time.
    Left,
    /// Shares the bottom with the terminal, one tool window at a time.
    Bottom,
    /// Right side, as notifications.
    Right,
}

pub struct ToolWindow {
    /// Unique across all built-in plugins.
    pub id: &'static str,
    pub title: crate::i18n::Text,
    /// Name of an icon of the IntelliJ set (`ui::icon_source`).
    pub icon: &'static str,
    pub dock: Dock,
    /// Its shortcut by default (several separated by commas), with the English names of the
    /// keys: the action `window.<id>` of the keymap, which the user can change.
    pub shortcut: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MarkKind {
    Added,
    Modified,
    /// Lines removed just before `line`.
    Deleted,
}

/// Change marker drawn next to the line numbers (0-based line).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LineMark {
    pub line: usize,
    pub kind: MarkKind,
    /// What the lines were before a change or a deletion, shown under the mouse: the same text
    /// for every line of a block.
    pub before: Option<std::sync::Arc<str>>,
    /// How to put the block back as it was (Rollback Lines): the same for every line of a block.
    pub revert: Option<std::sync::Arc<Revert>>,
}

/// What a block of changed lines was, to put it back in the document (Rollback Lines).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Revert {
    /// The lines of the block in the document (0-based, the end excluded): empty for lines
    /// deleted, which go back before `lines.start`.
    pub lines: std::ops::Range<usize>,
    /// The old lines, their ends included.
    pub text: String,
}

impl Revert {
    /// The range of `doc` to replace, and its old text, with the line ends of `doc`.
    pub fn edit(&self, doc: &str) -> (std::ops::Range<usize>, String) {
        let line_start = |line: usize| {
            if line == 0 {
                return 0;
            }
            doc.match_indices('\n')
                .nth(line - 1)
                .map_or(doc.len(), |(i, _)| i + 1)
        };
        let start = line_start(self.lines.start);
        let end = line_start(self.lines.end).max(start);
        let text = if doc.contains("\r\n") {
            self.text.replace("\r\n", "\n").replace('\n', "\r\n")
        } else {
            self.text.clone()
        };
        (start..end, text)
    }
}

impl MarkKind {
    pub fn color(self) -> Color32 {
        match self {
            Self::Added => Color32::from_rgb(98, 181, 67),
            Self::Modified => Color32::from_rgb(108, 153, 235),
            Self::Deleted => Color32::from_rgb(140, 145, 155),
        }
    }
}

/// How the editor shows a document: source, source and preview side by side, preview only, or
/// the rendered document edited in place (for the plugins that can, see
/// [`BuiltinPlugin::visual_editing`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum EditorLayout {
    Text,
    #[default]
    Split,
    Preview,
    Visual,
}

/// How the project tree shows a folder a plugin knows (a Git submodule).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FolderMark {
    /// The key of its icon (`icon_set`), instead of the folder.
    pub icon: &'static str,
    /// A short word after its name, in the secondary color.
    pub label: String,
    pub tooltip: String,
}

/// Entry of the command palette or of the editor gutter menu.
pub struct Command {
    pub id: &'static str,
    pub label: String,
}

/// What the commit changes in the files it takes whole before it is made, as IntelliJ's
/// "Before Commit" options.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CommitChecks {
    pub reformat: bool,
    pub optimize_imports: bool,
    /// Applies the fixes the language servers mark as safe.
    pub cleanup: bool,
}

impl CommitChecks {
    pub fn any(self) -> bool {
        self.reformat || self.optimize_imports || self.cleanup
    }
}

/// A fix of the problems of a file, safe to apply without asking.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProblemFix {
    pub path: PathBuf,
    /// The 0-based line of the problem it fixes; None for the fix of all the problems of the
    /// file.
    pub line: Option<usize>,
    pub title: String,
    pub edits: Vec<crate::languages::TextEdit>,
    /// The text the edits are for, hashed: they are applied only to that text.
    pub stamp: u64,
}

/// An error or warning found in a document, for the Problems window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub path: PathBuf,
    /// 0-based line and column, and length in characters.
    pub line: usize,
    pub column: usize,
    pub length: usize,
    /// 1 error, 2 warning, 3 information, 4 hint.
    pub severity: u8,
    pub message: String,
    pub source: String,
}

/// A tab of the editor, as plugins and the MCP server see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenDocument {
    pub path: Option<PathBuf>,
    pub title: String,
    pub dirty: bool,
    pub active: bool,
}

/// How what is run from a line of the editor went the last time.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RunState {
    New,
    Running,
    Passed,
    Failed,
}

/// A line of a document that can be run.
#[derive(Clone, PartialEq, Debug)]
pub struct RunMark {
    /// 0-based.
    pub line: usize,
    /// The tooltip of its icon: what it runs.
    pub label: String,
    pub state: RunState,
}

/// What a coverage run says of a line.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CoverState {
    Covered,
    /// It ran, but some of its branches never did.
    Partial,
    Uncovered,
}

impl CoverState {
    /// The color of its bar in the gutter, as IntelliJ's.
    pub fn color(self) -> Color32 {
        match self {
            Self::Covered => Color32::from_rgb(0x5F, 0xB8, 0x65),
            Self::Partial => Color32::from_rgb(0xE5, 0xB5, 0x3A),
            Self::Uncovered => Color32::from_rgb(0xE5, 0x5B, 0x5B),
        }
    }
}

/// A line of a document measured by a coverage run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CoverMark {
    /// 0-based.
    pub line: usize,
    pub state: CoverState,
    /// How many times it ran (for JaCoCo, the instructions of the line that ran).
    pub hits: u64,
}

/// How the breakpoint of a line is drawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BreakState {
    /// Set; no program is being debugged, or its adapter has not answered yet.
    Set,
    /// The adapter placed it: the program stops there.
    Verified,
    /// The adapter could not place it (no code on this line).
    Unverified,
    /// Turned off by the user, kept with its settings: a hollow dot.
    Disabled,
    /// On, but every breakpoint is muted: a grey dot.
    Muted,
}

impl BreakState {
    /// Whether the program may stop there, and its line is tinted.
    pub fn active(self) -> bool {
        matches!(self, BreakState::Set | BreakState::Verified)
    }
}

/// What a breakpoint does besides stopping, which its dot shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum BreakKind {
    /// It stops, each time.
    #[default]
    Line,
    /// It stops only when its condition holds, or after so many hits.
    Conditional,
    /// It writes a message and does not stop.
    Log,
}

/// A breakpoint of a document.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct BreakMark {
    /// 0-based.
    pub line: usize,
    pub state: BreakState,
    pub kind: BreakKind,
}

/// The active editor: where the caret is and what is selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorSnapshot {
    pub path: Option<PathBuf>,
    pub language: String,
    /// 1-based line and column of the caret.
    pub line: usize,
    pub column: usize,
    pub selection: Option<String>,
}

/// The active document, as the Structure window follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outline {
    /// Which document it is: another key, another document.
    pub key: u64,
    pub path: Option<PathBuf>,
    /// Changes with each edit of its text.
    pub revision: u64,
    /// The byte offset of the caret.
    pub cursor: usize,
}

/// What can be done to a run configuration from the Services window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunAction {
    /// Runs it, ending the run still going first (Rerun).
    Run,
    Stop,
    /// Shows its console.
    Show,
}

/// What a built-in plugin may ask the IDE.
pub trait Host {
    fn root(&self) -> &Path;
    fn active_file(&self) -> Option<PathBuf>;
    fn open_file(&mut self, path: PathBuf);
    /// Runs a command in a terminal of its own (a new tab), e.g. to start an AI.
    fn run_in_new_terminal(&mut self, _command: String) {}
    /// Runs a command of the project as a run configuration named `name`: a temporary one the
    /// run widget offers again, in a terminal tab of its own.
    fn run_configuration(&mut self, _name: String, command: String) {
        self.run_in_new_terminal(command);
    }
    /// Runs a command in the run console named `name`, without a run configuration: the console
    /// of the last run of that name is taken again (its run ended first), else a new one opens.
    /// For what a tool window follows (the logs of a container), one console each.
    fn run_console(&mut self, name: String, command: String) {
        self.run_configuration(name, command);
    }
    /// Runs the active file as the Run button does when there is no configuration.
    fn run_active_file(&mut self) {}
    /// The tabs of the editor.
    fn open_documents(&self) -> Vec<OpenDocument> {
        Vec::new()
    }
    /// The caret and selection of the active editor.
    fn editor_state(&self) -> Option<EditorSnapshot> {
        None
    }
    /// The problems of the open documents, and of the project once it was inspected.
    fn problems(&self) -> Vec<Problem> {
        Vec::new()
    }
    /// Looks for the syntax errors of every source file of the project, in the background.
    fn inspect_project(&mut self) {}
    /// Files read so far and files to read, while the project is being inspected.
    fn inspection_progress(&self) -> Option<(usize, usize)> {
        None
    }
    /// The syntax errors of these files, read now (the check before a commit).
    fn inspect_files(&self, _files: &[PathBuf]) -> Vec<Problem> {
        Vec::new()
    }
    /// Starts reformatting, optimizing the imports of and cleaning up these files, saved, before a
    /// commit; false when there is nothing to do. [`Host::commit_checks_done`] tells the end.
    fn start_commit_checks(&mut self, _files: &[PathBuf], _checks: CommitChecks) -> bool {
        false
    }
    /// Once the checks started before a commit are done and their changes written: how many
    /// files they changed.
    fn commit_checks_done(&mut self) -> Option<usize> {
        Some(0)
    }
    /// The safe fixes of the problems of these files, asked in the background.
    fn problem_fixes(&mut self, _files: &[PathBuf]) -> crate::languages::Oneshot<Vec<ProblemFix>> {
        crate::languages::Oneshot::ready(Vec::new())
    }
    /// Applies fixes to their files, those whose text did not change since, and saves them; how
    /// many files changed.
    fn apply_fixes(&mut self, _fixes: Vec<ProblemFix>) -> usize {
        0
    }
    /// Opens a file with a range selected: 0-based line, column and length in characters.
    fn open_at(&mut self, path: PathBuf, _line: usize, _column: usize, _length: usize) {
        self.open_file(path);
    }
    /// Opens Search Everywhere, as a double Shift does (from a web page, which keeps the keys).
    fn search_everywhere(&mut self) {}
    /// Opens Find in Files in the popup of Search Everywhere (Ctrl+Shift+F), with the selection.
    fn find_in_files(&mut self) {}
    /// Asks to switch projects; unsaved documents are confirmed first.
    fn open_project(&mut self, path: PathBuf);
    /// Saves the modified documents that have a path. False if one could not be saved.
    fn save_files(&mut self) -> bool;
    /// Reloads unmodified documents changed on disk and refreshes the project tree.
    fn reload_files(&mut self);
    fn show_tool_window(&mut self, tool: &'static ToolWindow);
    /// Status message, kept in the notification log. Messages starting with "Erreur : " (or
    /// "Error: ", see `i18n::error_message`) also show an error balloon.
    fn notify(&mut self, message: String);
    /// Balloon notification at the bottom right, as IntelliJ shows after a push or a failure.
    fn balloon(&mut self, title: &str, text: String, error: bool) {
        let prefix = match error {
            true => tr!("error_prefix"),
            false => "",
        };
        let colon = tr!("text");
        self.notify(format!("{prefix}{title}{colon}{text}"));
    }
    /// The run configuration chosen in the run widget: its name, its command and its folder
    /// (relative to the project, empty for the project). None: the current file is what runs.
    fn selected_run(&self) -> Option<(String, String, String)> {
        None
    }
    /// Shows a diff in a tab of the editor (the Git plugin, for a change or a commit).
    fn open_diff(&mut self, _request: crate::diff_tab::DiffRequest) {}
    /// Shows `text` in a read-only tab of the editor without a file, titled `title` and colored
    /// as a file of `extension` (`json`, `yaml`…). The same title opened again replaces its tab.
    fn open_text(&mut self, _title: String, _text: String, _extension: &str) {}
    /// The active document, for the Structure window. None without a document of text.
    fn outline(&self) -> Option<Outline> {
        None
    }
    /// Asks for the structure of the active document, as File Structure (Ctrl+F12) does.
    fn outline_symbols(&self) -> Option<crate::languages::Oneshot<Vec<crate::languages::Symbol>>> {
        None
    }
    /// Selects a range of bytes of the active document and scrolls to it.
    fn select_in_editor(&mut self, _range: std::ops::Range<usize>) {}
    /// Puts `text` in place of the selection of the active editor (at its caret), as an edit
    /// that can be undone.
    fn insert_text(&mut self, _text: &str) {}
    /// The text of the active document and the bytes of its selection (an empty range at the
    /// caret). None without a document of text.
    fn active_text(&self) -> Option<(String, std::ops::Range<usize>)> {
        None
    }
    /// The files of the project whose name matches `query` as Go to File finds them, the
    /// closest first.
    fn find_files(&mut self, _query: &str) -> Vec<PathBuf> {
        Vec::new()
    }
    /// Opens Settings on the page of the AI assistant (Tools > AI Assistant).
    fn open_ai_settings(&mut self) {}
    /// The run configurations of the project and how their last run went (none: not run).
    fn run_configurations(&self) -> Vec<(String, Option<crate::features::services::State>)> {
        Vec::new()
    }
    fn run_action(&mut self, _name: &str, _action: RunAction) {}
    /// What the plugins list in the Services window ([`BuiltinPlugin::services`]).
    fn plugin_services(&self) -> Vec<crate::features::services::Item> {
        Vec::new()
    }
}

#[allow(unused_variables)]
pub trait BuiltinPlugin {
    fn id(&self) -> &'static str;
    /// A tool window of the IDE itself rather than a plugin: not listed in the plugins page, and
    /// always on.
    fn core(&self) -> bool {
        false
    }
    /// Support for a programming language: its commands go in the Languages menu rather than
    /// in the Plugins one.
    fn language(&self) -> bool {
        false
    }
    /// The extensions of the files of a language (lowercase, without the dot): the language is
    /// `"auto"` in a project by default, on while the project has such a file.
    fn file_extensions(&self) -> &'static [&'static str] {
        &[]
    }
    /// A native plugin (`native.rs`): it is turned on and off with the external plugins, and
    /// is present only while it is on.
    fn external(&self) -> bool {
        false
    }
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    /// The plugin this one is a part of (`git` for GitHub): it is on only while its parent is,
    /// and the Plugins page shows it under it. It is still turned on and off by itself.
    fn parent(&self) -> Option<&'static str> {
        None
    }
    /// Whether the plugin has something to do in the open project (a `pom.xml` for Maven…).
    /// When it has not, its tool windows and its commands are hidden, as in IntelliJ; it still
    /// gets `update`, to notice when the project changes.
    fn applies(&self) -> bool {
        true
    }
    fn version(&self) -> &'static str {
        "0.0.1"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &[]
    }
    /// Called every frame before drawing: background work, project changes.
    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {}
    fn shortcuts(&mut self, ctx: &egui::Context, host: &mut dyn Host) {}
    fn file_saved(&mut self, path: &Path) {}
    /// The last tab of `path` closed: what the plugin kept for it (pictures, copies of the
    /// text) goes, and its memory with it.
    fn file_closed(&mut self, ctx: &egui::Context, path: &Path) {}
    /// Widgets after the project menu of the title bar.
    fn toolbar(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {}
    /// Widgets of the status bar, laid out right to left.
    fn status_bar(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {}
    fn tool_window(&mut self, id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {}
    /// What the plugin runs or connects to, for the Services window (Alt+8): a debug session,
    /// the contexts of Kubernetes. Asked only while that window shows.
    fn services(&self) -> Vec<crate::features::services::Item> {
        Vec::new()
    }
    /// Floating windows and dialogs.
    fn windows(&mut self, ctx: &egui::Context, host: &mut dyn Host) {}
    fn commands(&self) -> Vec<Command> {
        Vec::new()
    }
    fn run_command(&mut self, id: &str, host: &mut dyn Host) {}
    /// Entries of Search Everywhere for what is typed there (an address to open), first.
    fn query_commands(&self, query: &str) -> Vec<Command> {
        Vec::new()
    }
    /// An entry of [`BuiltinPlugin::query_commands`] was chosen for `query`.
    fn run_query_command(&mut self, id: &str, query: &str, host: &mut dyn Host) {}
    fn file_color(&self, path: &Path) -> Option<Color32> {
        None
    }
    /// A folder this plugin shows differently in the project tree (a Git submodule).
    fn folder_mark(&self, path: &Path) -> Option<FolderMark> {
        None
    }
    /// A short label after the name of a file or folder in the project tree, in its color (the
    /// coverage of the last run). Asked for each row drawn: a lookup, nothing slower.
    fn tree_label(&self, path: &Path) -> Option<(String, Color32)> {
        None
    }
    /// The ignore file that ignores `path` (`.gitignore`, `.dockerignore`…), when a plugin knows
    /// one does. The project tree shows what is ignored dimmed, with the name of the file that
    /// ignores it in a tooltip, and hides it when the user turns the eye off. Any plugin that
    /// reads an ignore file can say so: they are all asked, the first answer is shown.
    fn ignored_by(&self, path: &Path) -> Option<String> {
        None
    }
    /// Folder of the plugin whose `extensions` icons apply to every file of that extension
    /// (`image` for `image/extensions/png.svg`).
    fn extensions_dir(&self) -> Option<&'static str> {
        None
    }
    /// Icon of the files this plugin handles, in the project tree and the tabs: the key of an
    /// icon of the plugin (`icon_set`), e.g. `"mermaid/icon"`.
    fn file_icon(&self, path: &Path) -> Option<&'static str> {
        None
    }
    /// The icon of a file for this plugin: `file_icon`, else the one of its extension.
    fn file_icon_for(&self, path: &Path) -> Option<&'static str> {
        self.file_icon(path).or_else(|| {
            self.extensions_dir()
                .and_then(|dir| crate::icon_set::extension_icon(dir, path))
        })
    }
    fn line_marks(&mut self, path: &Path, text: &str) -> Vec<LineMark> {
        Vec::new()
    }
    /// The lines of the document that can be run (a test, a `main`): an icon takes the place of
    /// their number. `language` as `project::language` names it.
    fn run_marks(&mut self, path: &Path, language: &str, text: &str) -> Vec<RunMark> {
        Vec::new()
    }
    /// The lines of the document the last coverage run measured, sorted by line: a bar next to
    /// the change markers says whether each ran.
    fn coverage_marks(&mut self, path: &Path) -> Option<std::sync::Arc<[CoverMark]>> {
        None
    }
    /// The icon of a line of [`BuiltinPlugin::run_marks`] was clicked (0-based).
    fn run_mark(&mut self, path: &Path, line: usize, host: &mut dyn Host) {}
    /// The breakpoints of the document: a red dot takes the place of the number of their line.
    fn breakpoints(&mut self, path: &Path, text: &str) -> Vec<BreakMark> {
        Vec::new()
    }
    /// The number of a line was clicked (0-based), or Ctrl+F8 pressed on it: its breakpoint is
    /// set, or removed.
    fn toggle_breakpoint(&mut self, path: &Path, line: usize, host: &mut dyn Host) {}
    /// The line (0-based) of the document the debugged program is stopped at: the editor
    /// highlights it.
    fn execution_line(&self, path: &Path) -> Option<usize> {
        None
    }
    /// Text shown left of the line numbers, one line per editor line (e.g. blame annotations).
    fn annotations(&mut self, path: &Path) -> Option<String> {
        None
    }
    /// Entries of the menu of the project tree, for the files and folders selected there.
    fn tree_commands(&self, paths: &[PathBuf]) -> Vec<Command> {
        Vec::new()
    }
    /// An entry of [`BuiltinPlugin::tree_commands`] was chosen for `paths`.
    fn run_tree_command(&mut self, id: &str, paths: &[PathBuf], host: &mut dyn Host) {}
    fn gutter_commands(&self, path: &Path) -> Vec<Command> {
        Vec::new()
    }
    /// Entries of the project tree menu of a file, under the name of the plugin.
    fn file_commands(&self, path: &Path) -> Vec<Command> {
        Vec::new()
    }
    fn run_file_command(&mut self, id: &str, path: &Path, host: &mut dyn Host) {}
    /// The languages (as `project::language` names them) whose syntax coloring this plugin
    /// brings: the editor colors them only while the plugin is on. A language no plugin brings is
    /// colored by the IDE itself.
    fn languages(&self) -> &'static [&'static str] {
        &[]
    }
    /// Reformat Code (Ctrl+Alt+L) of languages that have no language server: each language with
    /// the function that gives the new text of a document.
    fn formatters(&self) -> &'static [(&'static str, crate::languages::format::Formatter)] {
        &[]
    }
    /// The linters and formatters the plugin brings on top of the languages (ESLint,
    /// Prettier…), for the files they cover.
    fn language_tools(&self) -> Option<std::sync::Arc<dyn crate::languages::external::External>> {
        None
    }
    /// The schemas of the JSON files this plugin knows (`package.json` for Node.js): they check
    /// the values of those files, complete their keys and describe them under the mouse.
    fn json_schemas(&self) -> &'static [crate::languages::json::Schema] {
        &[]
    }
    /// Icon of the plugin in the settings: [`card_icon`] for a plugin with a documentation card.
    fn icon(&self) -> &'static str {
        "settings"
    }
    /// Some when the plugin previews this document; the IDE then shows the layout switch
    /// at the top right of the editor, as IntelliJ does for Markdown.
    fn editor_layout(&self, path: &Path) -> Option<EditorLayout> {
        None
    }
    /// False when the layout switch makes no sense for this document (e.g. an image).
    fn layout_switch(&self, path: &Path) -> bool {
        true
    }
    /// True when the plugin displays this file itself: it is opened without being read as text.
    fn opens_binary(&self, path: &Path) -> bool {
        false
    }
    fn set_editor_layout(&mut self, path: &Path, layout: EditorLayout) {}
    /// Draws the preview of a document. `scroll` is the position of the source editor
    /// (0 to 1) when it just moved, for synchronized scrolling. The preview may edit the
    /// text, e.g. to tick a task list item.
    fn preview(&mut self, ui: &mut egui::Ui, path: &Path, text: &mut String, scroll: Option<f32>) {}
    /// True when the plugin edits this document in its rendered form: the layout switch then
    /// offers [`EditorLayout::Visual`].
    fn visual_editing(&self, path: &Path) -> bool {
        false
    }
    /// Draws the document rendered, and edits `text` from there.
    fn visual_editor(&mut self, ui: &mut egui::Ui, path: &Path, text: &mut String) {}
}

/// The icon of a plugin, by the name of its folder: the one of the front matter of its
/// documentation (`doc/en-US.md`), which the catalog of the documentation shows too; the gear
/// without one.
pub fn card_icon(plugin: &str) -> &'static str {
    crate::icon_set::plugin_icon(plugin).unwrap_or("settings")
}

pub fn all() -> Vec<Box<dyn BuiltinPlugin>> {
    vec![
        Box::new(crate::plugins::builtins::git::GitPlugin::default()),
        Box::new(crate::plugins::builtins::git::github::GitHubPlugin::default()),
        Box::new(crate::plugins::builtins::markdown::MarkdownPlugin::default()),
        Box::new(crate::plugins::builtins::mermaid::MermaidPlugin::default()),
        Box::new(crate::plugins::builtins::mcp::McpPlugin::default()),
        Box::new(crate::plugins::builtins::svg::SvgPlugin::default()),
        Box::new(crate::plugins::builtins::csv::CsvPlugin::default()),
        Box::new(crate::plugins::builtins::yaml::YamlPlugin),
        Box::new(crate::languages::javascript::JavaScriptPlugin),
        Box::new(crate::languages::rust::RustPlugin),
        Box::new(crate::languages::java::JavaPlugin),
        Box::new(crate::languages::css::CssPlugin),
        Box::new(crate::languages::html::HtmlPlugin),
        Box::new(crate::languages::python::PythonPlugin),
        Box::new(crate::languages::go::GoPlugin),
        Box::new(crate::languages::cpp::CppPlugin),
        Box::new(crate::languages::kotlin::KotlinPlugin),
        Box::new(crate::languages::csharp::CSharpPlugin),
        Box::new(crate::features::search::SearchPlugin::default()),
        Box::new(crate::features::problems::ProblemsPlugin::default()),
        Box::new(crate::features::todo::TodoPlugin::default()),
        Box::new(crate::features::structure::StructurePlugin::default()),
        Box::new(crate::features::services::ServicesPlugin::default()),
        Box::new(crate::features::testing::TestingPlugin::default()),
        Box::new(crate::features::debugging::DebuggingPlugin::default()),
        Box::new(crate::features::coverage::CoveragePlugin::default()),
        Box::new(crate::features::profiler::ProfilerPlugin::default()),
        Box::new(crate::features::local_history::LocalHistoryPlugin::default()),
        Box::new(crate::features::ai::chat::ChatPlugin::default()),
        Box::new(crate::plugins::builtins::image::ImagePlugin::default()),
        Box::new(crate::plugins::builtins::web::WebPlugin::default()),
        Box::new(crate::plugins::builtins::k8s::K8sPlugin::default()),
        Box::new(crate::plugins::builtins::docker::DockerPlugin::default()),
        Box::new(crate::plugins::builtins::http::HttpPlugin::default()),
        Box::new(crate::plugins::builtins::node::NodePlugin::default()),
        Box::new(crate::plugins::builtins::cargo::CargoPlugin::default()),
        Box::new(crate::plugins::builtins::runtimes::RuntimesPlugin::default()),
        Box::new(crate::plugins::builtins::jupyter::JupyterPlugin::default()),
        Box::new(crate::plugins::builtins::maven::MavenPlugin::default()),
        Box::new(crate::plugins::builtins::gradle::GradlePlugin::default()),
        Box::new(crate::plugins::builtins::translations::TranslationsPlugin::default()),
    ]
}

#[cfg(test)]
#[path = "../../test/plugins/builtin/tests.rs"]
mod tests;
