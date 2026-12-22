use crate::{
    i18n::Text,
    icons,
    plugins::{
        self, Plugin,
        builtin::{self, BuiltinPlugin, Dock, EditorLayout, Host, ToolWindow},
    },
    project::{self, Document},
    terminal::{Shell, Terminal},
    terminal_layout::Node,
    theme,
    ui::{self, Theme},
};
use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontId, Margin, Rect, RichText, Sense, Stroke, StrokeKind,
    containers::menu::MenuButton, pos2, vec2,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

mod appearance;
mod bookmarks;
mod commit_checks;
mod disk_watch;
mod file_index;
mod folder_details;
mod fonts_page;
mod gist_sync;
mod groups;
pub(crate) mod history;
mod inspect;
mod navigation;
mod open_documents;
mod plugins_page;
mod portable;
mod project_structure;
mod projects_page;
mod reformat;
mod run_configs;
mod run_console;
mod server_edits;
mod settings_page;
mod split;
mod stripe;
mod symbols;
mod terminal_windows;
use crate::editor::FormatRequest;
use crate::languages::lsp::members::Members;
use settings_page::{Draft, Page, RunTool};

const TITLE_HEIGHT: f32 = 40.0;
/// Least width of the dropdowns of the main menu.
const MENU_WIDTH: f32 = 240.0;
/// Size of the window that opens without a project, in points.
const START_SCREEN_SIZE: [f32; 2] = [980.0, 680.0];
const STATUS_HEIGHT: f32 = 28.0;
const STRIPE_WIDTH: f32 = 40.0;
const HEADER_HEIGHT: f32 = 38.0;
const CLOSE_HOVER: Color32 = Color32::from_rgb(0xE8, 0x11, 0x23);

/// The IDE's own tool windows, next to those of the built-in plugins.
static PROJECT_TOOL: ToolWindow = ToolWindow {
    id: "project",
    title: Text("project"),
    icon: "project",
    dock: Dock::Left,
    shortcut: "Alt+1",
};
static TERMINAL_TOOL: ToolWindow = ToolWindow {
    id: "terminal",
    title: Text("terminal"),
    icon: "terminal",
    dock: Dock::Bottom,
    shortcut: "Alt+F12, Ctrl+`",
};
static NOTIFICATIONS_TOOL: ToolWindow = ToolWindow {
    id: "notifications",
    title: Text("notifications"),
    icon: "notifications",
    dock: Dock::Right,
    shortcut: "",
};

/// Actions of Search Everywhere and of the main menu: (label, action of the keymap, icon).
const ACTIONS: [(Text, &str, &str); 23] = [
    (Text("open_project_dialog"), "", "project"),
    (Text("open_file_dialog"), "file.open", "openNewTab"),
    (Text("save_all"), "file.save", "save"),
    (Text("terminal"), "window.terminal", "terminal"),
    (Text("settings_dialog"), "file.settings", "settings"),
    (Text("plugins_dialog"), "", "settings"),
    (Text("run_current_file"), "run.run", "run"),
    (Text("refresh_project"), "", "refresh"),
    (Text("open_project_new_window"), "", "openNewTab"),
    (Text("new_file_project"), "", "add"),
    (Text("notifications"), "", "notifications"),
    (Text("reformat_code"), "code.reformat", "edit"),
    (Text("optimize_imports"), "code.optimize_imports", "edit"),
    (Text("projects.all"), "", "project"),
    (Text("toggle_bookmark"), "bookmarks.toggle", "add"),
    (Text("show_bookmarks"), "bookmarks.show", "project"),
    (Text("show_history"), "", "refresh"),
    (Text("split_right"), "", "sideBySide"),
    (Text("split_down"), "", "unified"),
    (Text("close_split"), "", "editorOnly"),
    (Text("inspect_code"), "", "problems"),
    (Text("override_methods"), "code.override_methods", "edit"),
    (Text("implement_methods"), "code.implement_methods", "edit"),
];

/// The actions of the debugger, in the Run menu and Find Action: (label, action of the keymap,
/// command of the `debugging` plugin, which handles the keys itself).
const DEBUG_ACTIONS: [(Text, &str, &str); 6] = [
    (Text("debug"), "debug.debug", "debug"),
    (
        Text("toggle_line_breakpoint"),
        "debug.toggle_breakpoint",
        "toggle_breakpoint",
    ),
    (Text("step_over"), "debug.step_over", "step_over"),
    (Text("step_into"), "debug.step_into", "step_into"),
    (Text("step_out"), "debug.step_out", "step_out"),
    (Text("resume_program"), "debug.resume", "resume"),
];

/// The plugin of [`DEBUG_ACTIONS`].
const DEBUGGER: &str = "debugging";

/// Whether a command of a plugin is one of [`DEBUG_ACTIONS`], listed with the actions of the
/// IDE already.
fn debug_action(plugin: &str, command: &str) -> bool {
    plugin == DEBUGGER && DEBUG_ACTIONS.iter().any(|(_, _, id)| *id == command)
}

/// The shortcuts the keymap does not change (moving the caret and selecting, the bookmark
/// numbers, the switcher, double Shift): Settings > Keymap lists them, read-only. The commands
/// of the editor are actions of the keymap. (keys, action)
const SHORTCUTS: [(Text, Text); 9] = [
    (Text("double_shift_ctrl_p"), Text("search_everywhere")),
    (Text("ctrl_shift_m"), Text("matching_bracket_brace")),
    (Text("f7_shift_f7"), Text("next_previous_difference")),
    (Text("esc"), Text("give_keyboard_back_ide_terminal")),
    (Text("ctrl_tab"), Text("switch_file")),
    (Text("ctrl_shift_1_9"), Text("numbered_bookmark")),
    (Text("ctrl_1_9"), Text("go_numbered_bookmark")),
    (Text("alt_shift_click"), Text("add_remove_caret")),
    (Text("ctrl_click"), Text("go_declaration_usages")),
];

/// What to select once a document is open.
#[derive(Clone, Debug)]
enum NavTarget {
    Place(crate::languages::Location),
    Offset(usize),
}

/// A place in a file: where the caret was.
#[derive(Clone, Debug, PartialEq)]
struct NavPoint {
    path: PathBuf,
    offset: usize,
}

/// The place typed in "go to line": `12` or `12:5`, 1-based.
fn line_hit(query: &str) -> Option<Hit> {
    let (line, column) = query.split_once(':').unwrap_or((query, ""));
    let line: usize = line.trim().parse().ok().filter(|&l| l > 0)?;
    let column: usize = column.trim().parse().ok().filter(|&c| c > 0).unwrap_or(1);
    Some(Hit {
        mark: None,
        label: trf!("line_column", line = line, column = column),
        hint: tr!("enter_go_there").into(),
        icon: Some("search"),
        file: None,
        target: Target::Line(line - 1, column - 1),
    })
}

/// Identifies a document for the language service: by its path, or by its tab when untitled.
fn doc_key(path: &Option<PathBuf>, index: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    match path {
        Some(path) => path.hash(&mut hasher),
        None => ("untitled", index).hash(&mut hasher),
    }
    hasher.finish()
}

/// Colors of the project badge, picked from the project name as IntelliJ does.
const PROJECT_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x25, 0x9F, 0xB3),
    Color32::from_rgb(0x8F, 0x6C, 0xE0),
    Color32::from_rgb(0xD9, 0x7A, 0x3F),
    Color32::from_rgb(0x4C, 0x9F, 0x58),
    Color32::from_rgb(0xD0, 0x5C, 0x7C),
    Color32::from_rgb(0x3F, 0x7F, 0xE0),
    Color32::from_rgb(0xB8, 0x9B, 0x2E),
    Color32::from_rgb(0x5E, 0x8C, 0x9E),
];

/// The options of the IDE, kept in `settings.json` of the data folder of Atelier
/// (`%LOCALAPPDATA%\Atelier` on Windows, `~/Library/Application Support/Atelier` on macOS,
/// `$XDG_DATA_HOME/Atelier` or `~/.local/share/Atelier` on Linux).
#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Settings {
    /// The theme of Atelier that is used, by its place in `theme::builtin`. With a theme of
    /// the user (`theme_name`), the one it looks like: what an older Atelier falls back to.
    theme: usize,
    /// The theme of the user that is used, by its name; none for a theme of Atelier.
    theme_name: Option<String>,
    /// The interface is light or dark as the system is, with the two themes below.
    theme_follow_system: bool,
    theme_light: Option<String>,
    theme_dark: Option<String>,
    font_size: f32,
    /// The size of the code in presentation mode, in points; 0 for the default one.
    presentation_font_size: f32,
    recent: Vec<PathBuf>,
    /// The external plugins that are on in the project (`<project>::<id>`), and the built-in
    /// plugins that are off in it. They are kept in the project (`.atelier/config.json`, see
    /// `Ide::load_project_plugins`), not here: an older `settings.json` that has them only gives
    /// the state of the plugins a project has not decided yet.
    #[serde(skip_serializing)]
    enabled_plugins: BTreeSet<String>,
    #[serde(skip_serializing)]
    disabled_builtins: BTreeSet<String>,
    /// Ctrl + mouse wheel changes the editor font size unless this is set.
    wheel_zoom_off: bool,
    /// What the editor shows besides the code; each is on unless set here.
    inlay_hints_off: bool,
    sticky_lines_off: bool,
    breadcrumbs_off: bool,
    spellcheck_off: bool,
    /// The names declared in the code are not spell checked.
    spellcheck_names_off: bool,
    /// No schema of SchemaStore is downloaded for the JSON and YAML files.
    remote_schemas_off: bool,
    /// Files that an ignore file (`.gitignore`…) names are hidden from the project tree.
    hide_ignored: bool,
    /// No check of the code before a commit.
    commit_check_off: bool,
    /// A folder that carries the settings from a machine to another (OneDrive, Dropbox…).
    sync_folder: Option<PathBuf>,
    /// The private Gist that carries the settings from a machine to another, and what this
    /// machine knows of it.
    gist_sync: gist_sync::State,
    /// The fonts of the interface and of the code.
    fonts: ui::Fonts,
    /// What the user answered when offered to connect an AI to the MCP server of a project,
    /// by `project|ai`.
    mcp_choices: BTreeMap<String, bool>,
    /// When each project was last opened, in seconds since 1970, for the Projects page.
    opened: BTreeMap<PathBuf, u64>,
    /// The language of the interface; the one of the system until the user picks one.
    /// Its identifier (`fr_FR`, `en_US`).
    language: Option<String>,
    /// The last window closed was maximized: the next one opens maximized.
    window_maximized: bool,
    /// The buttons of the tool windows the user moved or hid (see `stripe`).
    stripes: stripe::Layout,
    /// The shortcuts the user changed in Settings > Keymap.
    keymap: crate::keymap::Overrides,
    /// The AI assistant: its providers and the model of each use (Settings > Tools > AI
    /// Assistant). Their API keys are in the credential store of the system, not here.
    ai: crate::features::ai::settings::Settings,
}

impl Settings {
    /// The theme the user wants.
    fn theme_choice(&self) -> theme::Choice {
        let default = theme::Choice::default();
        theme::Choice {
            name: self.theme_name.clone().unwrap_or_else(|| {
                let themes = theme::builtin();
                themes[self.theme.min(themes.len() - 1)].0.clone()
            }),
            follow_system: self.theme_follow_system,
            light: self.theme_light.clone().unwrap_or(default.light),
            dark: self.theme_dark.clone().unwrap_or(default.dark),
        }
    }

    /// Keeps the theme the user wants. `themes` tells the themes of Atelier from the others.
    fn set_theme_choice(&mut self, choice: &theme::Choice, themes: &theme::Themes) {
        let builtin = theme::builtin()
            .iter()
            .position(|(name, _)| name.eq_ignore_ascii_case(&choice.name));
        match builtin {
            Some(index) => {
                self.theme = index;
                self.theme_name = None;
            }
            None => {
                // The theme of Atelier of the same kind, for an Atelier that does not know
                // the themes of the user.
                let dark = themes.get(&choice.name).is_none_or(|t| t.dark);
                self.theme = theme::default_index(dark);
                self.theme_name = Some(choice.name.clone());
            }
        }
        self.theme_follow_system = choice.follow_system;
        self.theme_light = Some(choice.light.clone());
        self.theme_dark = Some(choice.dark.clone());
    }
}

/// How long a jump to a file that is not open waits for it to be read, before leaving it to
/// the next frames.
const JUMP_WAIT: Duration = Duration::from_millis(40);

/// The room between the background of a row of the project list and what is written in it.
const PROJECT_ROW_PAD: f32 = 12.0;

/// The rows Search Everywhere shows at once; the others are scrolled to.
const PALETTE_ROWS: usize = 16;
/// The room above the first row of its list and under the last one.
const PALETTE_PAD: f32 = 6.0;

/// The projects the Projects page keeps; the project widget shows the first ten.
const MAX_RECENT: usize = 50;

/// Whether an `"auto"` plugin is on in the project at `root`: Git while it has a `.git` (a
/// folder, or the file of a worktree or a submodule), the others always.
/// The extensions of the files of a project (lowercase), out of its dependencies, build output and
/// hidden folders, for the languages left to the IDE. A huge project is read in part only.
pub(crate) fn project_extensions(root: &Path) -> BTreeSet<String> {
    const MAX_ENTRIES: usize = 50_000;
    let mut found = BTreeSet::new();
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES {
                return found;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || crate::project::is_library(&name) {
                continue;
            }
            match entry.file_type() {
                Ok(t) if t.is_dir() => stack.push(entry.path()),
                Ok(_) => {
                    if let Some((_, extension)) = name.rsplit_once('.') {
                        found.insert(extension.to_ascii_lowercase());
                    }
                }
                Err(_) => {}
            }
        }
    }
    found
}

/// Whether the system asks for a dark interface, when it says.
fn system_dark(ctx: &egui::Context) -> Option<bool> {
    ctx.system_theme().map(|theme| theme == egui::Theme::Dark)
}

fn settings_path() -> PathBuf {
    crate::cli::data_dir().join("settings.json")
}

fn load_settings(path: &Path) -> Option<Settings> {
    let text = fs::read_to_string(path).ok()?;
    serde_json::from_str(&text).ok()
}

/// Puts into `file` the options of `mine` that differ from `base`: the other options stay as
/// another window wrote them. Several windows of the IDE share one file, and the last one to
/// write used to put back the old value of what the others had just changed.
fn merge_settings(
    file: &mut serde_json::Value,
    mine: &serde_json::Value,
    base: &serde_json::Value,
) {
    let (Some(file), Some(mine)) = (file.as_object_mut(), mine.as_object()) else {
        return;
    };
    for (key, value) in mine {
        if base.get(key) != Some(value) {
            file.insert(key.clone(), value.clone());
        }
    }
}

/// Writes the settings through a temporary file, so that a crash never leaves half a file.
#[cfg(test)]
fn save_settings(path: &Path, settings: &Settings) -> anyhow::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let temporary = path.with_extension("json.tmp");
    fs::write(&temporary, serde_json::to_string_pretty(settings)?)?;
    fs::rename(&temporary, path)?;
    Ok(())
}

#[derive(Clone)]
enum Pending {
    Close(usize),
    Project(PathBuf),
    Quit,
}

/// What closes once the programs running in terminals may be stopped.
#[derive(Clone, Copy, PartialEq, Debug)]
enum TerminalClose {
    /// The active pane of the Terminal panel.
    Pane,
    /// A tab of the Terminal panel.
    Tab(usize),
    /// The active pane of a terminal window, or the window.
    WindowPane(egui::ViewportId),
    Window(egui::ViewportId),
    /// The IDE.
    Quit,
}

struct Note {
    title: String,
    text: String,
    error: bool,
    at: Instant,
    /// What its balloon offers to do.
    action: Option<NoteAction>,
}

/// What a notification offers to do.
#[derive(Clone, Debug)]
enum NoteAction {
    /// Puts back the settings kept before a bundle of the Gist was taken.
    RestoreSettings(PathBuf),
}

impl Note {
    /// The message as the copy button of a notification puts it in the clipboard.
    fn copy_text(&self) -> String {
        match (self.title.is_empty(), self.text.is_empty()) {
            (true, _) => self.text.clone(),
            (false, true) => self.title.clone(),
            (false, false) => format!(
                "{}
{}",
                self.title, self.text
            ),
        }
    }
}

#[derive(Clone)]
enum Target {
    /// A 0-based line and column of the active document.
    Line(usize, usize),
    Action(usize),
    /// An action of View > Appearance.
    Appearance(appearance::Toggle),
    Builtin(&'static str, &'static str),
    /// An entry a plugin offers for the text typed, with that text.
    Query(&'static str, &'static str, String),
    Tab(usize),
    File(PathBuf),
    /// A 0-based line of a file: a symbol.
    Place(PathBuf, usize),
    /// A saved version of the active file, to go back to.
    Version(PathBuf),
    /// A match of the text in a file: 0-based line, column and length in characters.
    Text(PathBuf, usize, usize, usize),
}

/// A line of Find in Files on one row, its match highlighted, cut with `…`; a match far in a
/// long line is brought into view by cutting the start of the line.
fn marked(
    ui: &egui::Ui,
    text: &str,
    (start, end): (usize, usize),
    color: egui::Color32,
    max_width: f32,
) -> Arc<egui::Galley> {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = (start.min(chars.len()), end.min(chars.len()));
    let font = FontId::proportional(13.0);
    let width = |s: &str| {
        ui.painter()
            .layout_no_wrap(s.to_string(), font.clone(), color)
            .size()
            .x
    };
    // The start is cut when the match would not fit after it.
    let mut from = 0;
    let to_end: String = chars[..end].iter().collect();
    if width(&to_end) > max_width * 0.8 {
        from = start.saturating_sub(12);
    }
    let part = |a: usize, b: usize| chars[a..b].iter().collect::<String>();
    let plain = egui::TextFormat::simple(font.clone(), color);
    let mut job = egui::text::LayoutJob::default();
    if from > 0 {
        job.append("…", 0.0, plain.clone());
    }
    job.append(&part(from, start), 0.0, plain.clone());
    job.append(
        &part(start, end),
        0.0,
        egui::TextFormat {
            background: egui::Color32::from_rgba_unmultiplied(255, 200, 40, 90),
            ..plain.clone()
        },
    );
    job.append(&part(end, chars.len()), 0.0, plain);
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

/// The search of the text typed in Search Everywhere through the files of the project, in the
/// background: its results arrive while the popup is open.
struct PaletteText {
    query: String,
    /// The matches searched at most.
    limit: usize,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    /// The search went through the whole project, or stopped at `limit`.
    done: Arc<std::sync::atomic::AtomicBool>,
    rx: std::sync::mpsc::Receiver<crate::search::FileHits>,
    hits: Vec<Hit>,
}

/// Text shorter than this is not searched in the files: it would match everything.
const TEXT_MIN_QUERY: usize = 3;
/// Matches of the text shown at most.
const TEXT_MAX_HITS: usize = 40;
/// Matches shown at most by Find in Files (Ctrl+Shift+F); the Find window shows them all.
const FIND_MAX_HITS: usize = 500;

/// What a kept search depends on: the popup mode, what is typed and the list searched.
#[derive(Clone, PartialEq, Eq)]
struct PaletteKey {
    mode: PaletteMode,
    query: String,
    version: (usize, u64),
}

/// What the Search Everywhere popup is asked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PaletteMode {
    Everywhere,
    Recent,
    Line,
    /// Go to Symbol (Ctrl+N).
    Symbols,
    /// Find Action (Ctrl+Shift+A): the actions and commands only.
    Actions,
    /// Recent Locations (Ctrl+Shift+E).
    Locations,
    /// The bookmarks (Shift+F11).
    Bookmarks,
    /// The saved versions of the active file (Local History).
    History,
    /// Find in Files (Ctrl+Shift+F): the text in the files of the project only.
    Text,
}

#[derive(Clone)]
struct Hit {
    label: String,
    hint: String,
    icon: Option<&'static str>,
    file: Option<PathBuf>,
    target: Target,
    /// The characters of `label` that matched, highlighted: a match of Find in Files.
    mark: Option<(usize, usize)>,
}

pub struct Ide {
    settings: Settings,
    /// The settings as they were when this window read or wrote them: what changed since is
    /// what this window has to write, the rest belongs to the other windows.
    settings_base: serde_json::Value,
    /// The plugins `settings.json` turned on and off before they were kept per project: the
    /// state of a plugin a project has not decided yet.
    legacy_plugins: (BTreeSet<String>, BTreeSet<String>),
    /// The built-in plugins the project leaves to the IDE (`"auto"`), and when the IDE last
    /// checked whether they should be on.
    auto_plugins: BTreeSet<String>,
    auto_checked: Instant,
    /// The extensions of the files of the project, for the languages left to the IDE, and
    /// when they were read.
    project_extensions: Option<(Instant, BTreeSet<String>)>,
    root: PathBuf,
    documents: Vec<Document>,
    active: usize,
    /// Directory listings, cached until refresh: (path, is_dir).
    tree: BTreeMap<PathBuf, Vec<(PathBuf, bool)>>,
    /// Modification time of each listed folder when it was read: a change means the folder
    /// gained or lost entries.
    tree_stamps: BTreeMap<PathBuf, Option<std::time::SystemTime>>,
    expanded: BTreeSet<PathBuf>,
    tree_selected: Option<PathBuf>,
    /// Every selected entry when several are (Ctrl or Shift click); empty otherwise.
    tree_multi: BTreeSet<PathBuf>,
    /// Where a Shift selection starts.
    tree_anchor: Option<PathBuf>,
    /// What a drag in the tree carries: the selection, when the grabbed row is part of it.
    tree_drag_set: Vec<PathBuf>,
    /// The entries copied (false) or cut (true) in the tree, for Paste.
    tree_clipboard: Option<(Vec<PathBuf>, bool)>,
    terminals: Vec<TerminalTab>,
    active_terminal: usize,
    next_pane: u64,
    drag: Option<Drag>,
    /// Shells found on this machine, listed the first time the menu opens.
    shells: Option<Vec<Shell>>,
    terminal_error: String,
    last_watch: Instant,
    /// The themes of Atelier and of the user, and when their files were last looked at.
    themes: theme::Themes,
    last_theme_check: Instant,
    /// The theme the window is drawn with.
    theme_now: Theme,
    /// Whether the system was dark the last time the theme was applied, when it says.
    system_dark: Option<bool>,
    /// The dates of the open files and listed folders, asked in the background.
    disk_watch: disk_watch::Watch,
    /// The reading of the extensions of the project under way, and the project it reads.
    extensions_job: Option<(PathBuf, std::sync::mpsc::Receiver<BTreeSet<String>>)>,
    /// The plugins that were on when the languages were last told (a hash of their names).
    languages_key: Option<u64>,
    show_terminal: bool,
    show_project: bool,
    /// The main menu is spread over the title bar, as when its button is clicked in IntelliJ.
    main_menu_open: bool,
    /// One of its menus was open on the previous frame.
    main_menu_popup: bool,
    show_notifications: bool,
    show_settings: bool,
    /// The Projects page, open, and its search.
    show_projects: bool,
    projects_filter: String,
    /// Started without a folder: the window shows the Projects page alone, until a project
    /// is opened or created.
    start_screen: bool,
    /// The dialog that creates a project: its name and the folder it goes in.
    new_project: Option<projects_page::NewProject>,
    /// The native window, placed and kept on the taskbar of its monitor.
    window: Option<crate::window::Window>,
    /// The project chosen on the start screen, opened by the next frame.
    pending_start: Option<PathBuf>,
    /// The files of the open documents the last frame, to tell the plugins which are closed.
    open_paths: Vec<PathBuf>,
    settings_page: Page,
    /// What the settings dialog edits, and the settings it started from.
    settings_draft: Draft,
    settings_original: Draft,
    settings_filter: String,
    /// The Fonts page: its search and the fonts being installed.
    fonts_page: fonts_page::State,
    run_tools: Vec<RunTool>,
    /// The dialog opened this frame: the key that opened it is not its own.
    settings_fresh: bool,
    /// The Reformat File dialog, open with its choices, and the choices of the last time.
    reformat_dialog: Option<reformat::Choice>,
    reformat_choice: reformat::Choice,
    /// The Project Structure dialog (Ctrl+Alt+Shift+S).
    project_structure: Option<project_structure::Dialog>,
    plugin_filter: String,
    /// When the font size last changed with the wheel, to show it briefly.
    zoom_hint: Option<Instant>,
    plugin_selected: Option<String>,
    /// The tab of the Plugins page: 0 installed, 1 available.
    plugin_tab: usize,
    /// The plugins one can install, and those being downloaded.
    plugin_catalog: crate::plugins::catalog::Store,
    show_palette: bool,
    /// The title the window has now, to send it again only when it changes.
    window_title: String,
    /// An AI started in a terminal (pane id) that the user is asked to connect to the MCP server.
    mcp_offer: Option<(u64, crate::plugins::builtins::mcp::agents::Agent)>,
    /// What the command line (`atelier <path>`) reaches this IDE through.
    cli: Option<crate::cli::Server>,
    /// The context graph of the project: kept in `.atelier/graph` while the user leaves it on.
    graph: crate::graph::Service,
    palette_mode: PaletteMode,
    /// The run configurations, and the project they were read for.
    run_configs: (PathBuf, run_configs::RunConfigs),
    /// The last run of each configuration: its console and how it went.
    run_panes: std::collections::HashMap<String, run_console::RunSession>,
    /// What the plugins list in the Services window, gathered while it shows.
    plugin_services: Vec<crate::features::services::Item>,
    run_dialog: Option<run_configs::Dialog>,
    symbol_index: symbols::Index,
    /// Files in the order they were last used, the most recent first.
    recent_files: Vec<PathBuf>,
    show_new_file: bool,
    find: crate::find::Find,
    /// A find action asked for outside the bar (F3).
    find_request: Option<crate::find::Action>,
    palette_query: String,
    /// The file chosen in the switcher (Ctrl+Tab), while Ctrl is held.
    switcher: Option<usize>,
    /// The second editor beside the first one (Split Right).
    /// The groups of the editor other than the main one, their layout in the main window, the
    /// windows of their own with theirs, and the counters that give their ids.
    groups: Vec<groups::Group>,
    editor_layout: crate::terminal_layout::Node<u64>,
    group_count: u64,
    windows: Vec<groups::Window>,
    window_count: u64,
    /// Terminal tabs in windows of their own.
    terminal_windows: Vec<terminal_windows::TerminalWindow>,
    /// The tab being dragged, and the window it was grabbed in.
    tab_drag: Option<(groups::TabDrag, egui::ViewportId)>,
    /// The groups of each window and their place, where a dragged tab may be dropped.
    drop_targets: std::collections::HashMap<egui::ViewportId, Vec<(u64, Rect)>>,
    /// Where each window is on the screen (the top left corner of its content).
    viewport_origins: std::collections::HashMap<egui::ViewportId, egui::Pos2>,
    /// The group of another window a tab dragged out of its window would land on, and the side.
    cross_drop: Option<(egui::ViewportId, u64, groups::Side)>,
    /// Windows of their own (by a group of theirs) going back into the main window.
    attach_requests: Vec<u64>,
    /// The tab bar of the main group, where a dragged tab is moved rather than dropped.
    main_bar: Option<Rect>,
    /// A saved version of the active file, set against the text now (Local History).
    comparison: Option<history::Comparison>,
    /// What Inspect Code found in the project files.
    inspection: Option<inspect::Inspection>,
    /// The checks of a commit that change the code (Reformat, Optimize Imports, Cleanup) at work.
    commit_checks: Option<crate::languages::Oneshot<Vec<commit_checks::Changed>>>,
    /// The lines to come back to, and the document and revision they were last matched to.
    bookmarks: Vec<bookmarks::Bookmark>,
    bookmark_rev: (usize, u64),
    /// The description and number being given to a bookmark (Ctrl+F11).
    bookmark_dialog: Option<bookmarks::Dialog>,
    palette_index: usize,
    /// Files of the project for Search Everywhere, listed in the background.
    file_index: file_index::Index,
    /// The last search of the files or symbols, kept while what it depends on is the same.
    palette_cache: Option<(PaletteKey, Vec<Hit>)>,
    palette_text: Option<PaletteText>,
    new_name: String,
    tree_dialog: Option<TreeDialog>,
    /// The recent projects last given to the Jump List of Windows.
    jump_list: Vec<PathBuf>,
    /// File or folder dragged in the tree, and the folder it is over (this frame, last frame).
    tree_drag: Option<PathBuf>,
    tree_drop: Option<PathBuf>,
    tree_drop_next: Option<PathBuf>,
    /// Folder the dragged entry hovers and since when: it opens after a short delay.
    tree_hover: Option<(PathBuf, Instant)>,
    /// Files last dragged out of the window, and when: dropped back on it, they are not opened.
    dragged_out: Option<(Vec<PathBuf>, Instant)>,
    scroll_to_selected: bool,
    doc_drag: Option<usize>,

    /// Rectangle of each tree row drawn last, for the tests that drive the mouse.
    #[cfg(test)]
    row_rects: Vec<(PathBuf, Rect)>,
    /// Text to put in the clipboard at the next frame.
    pending_copy: Option<String>,
    plugins: Vec<Plugin>,
    plugin_errors: Vec<String>,
    status: String,
    logged_status: String,
    notes: Vec<Note>,
    /// Notifications shown as balloons, by index in `notes`.
    balloons: Vec<usize>,
    /// The settings synced through a private Gist.
    gist: gist_sync::Gist,
    pending: Option<Pending>,
    /// Project waiting for the "this window / new window" choice.
    project_choice: Option<PathBuf>,
    /// A terminal, or the IDE, waiting to be closed while programs still run in its shells,
    /// and the names of these programs.
    terminal_close: Option<(TerminalClose, Vec<String>)>,
    /// The programs of the terminals were asked about before quitting.
    quit_checked: bool,
    can_quit: bool,
    cursor: (usize, usize),
    /// Language intelligence (completion, problems, tooltips) for the open project.
    languages: Arc<crate::languages::Service>,
    /// Wakes the interface when the language service has an answer.
    repaint: Arc<dyn Fn() + Send + Sync>,
    /// Errors and warnings of the active document.
    problems: (usize, usize),
    /// Places left by Ctrl+click and the like, to come back to (Ctrl+Alt+Left) and return to.
    nav_back: Vec<NavPoint>,
    nav_forward: Vec<NavPoint>,
    /// A place to select once its document is loaded.
    pending_nav: Option<(PathBuf, NavTarget)>,
    /// Raised by the dev supervisor (`cargo dev`) to swap this process for a new build.
    reload: Option<Arc<AtomicBool>>,
    builtins: Vec<Box<dyn BuiltinPlugin>>,
    /// The parent of each sub-plugin, kept apart: `builtins` is taken out while a plugin runs.
    builtin_parents: std::collections::HashMap<&'static str, &'static str>,
    /// Built-in tool window shown instead of the project view.
    left_tool: Option<&'static ToolWindow>,
    /// A plugin's tool window on the right (npm, Maven, Gradle), in the place of the notifications.
    right_tool: Option<&'static ToolWindow>,
    /// Built-in tool window shown instead of the terminal.
    bottom_tool: Option<&'static ToolWindow>,
    /// Tool window that has the focus (blue stripe button); None for the editor.
    focus: Option<&'static str>,
    panel_rects: Vec<(Option<&'static str>, Rect)>,
    /// The button of a stripe being dragged to another place.
    stripe_drag: Option<&'static ToolWindow>,
    /// The buttons of the stripes drawn this frame: their group, their tool window, their place.
    stripe_rects: Vec<(stripe::Slot, &'static str, Rect)>,
    /// The left stripe and the right one, as drawn this frame.
    stripe_areas: [Option<Rect>; 2],
    shift_down: bool,
    last_shift: Option<Instant>,
    /// Source editor scroll position (0 to 1), and its last change for the preview to follow.
    editor_scroll: f32,
    scroll_sync: Option<f32>,
    /// Full screen, distraction-free, Zen and presentation modes (View > Appearance).
    appearance: appearance::Appearance,
}

/// What survives a dev-mode reload. Unsaved text is kept, so a reload never loses work.
#[derive(Deserialize, Serialize)]
struct Session {
    root: PathBuf,
    documents: Vec<(Option<PathBuf>, String)>,
    active: usize,
    show_terminal: bool,
    show_project: bool,
    #[serde(default)]
    expanded: BTreeSet<PathBuf>,
    /// Open tool windows, by id.
    #[serde(default)]
    tools: Vec<String>,
}

/// The characters of `query` are in `text` in this order, not necessarily next to each other.
fn in_order(query: &str, text: &str) -> bool {
    let mut rest = text.chars();
    query
        .chars()
        .filter(|c| !c.is_whitespace())
        .all(|c| rest.any(|t| t == c))
}

fn initials(name: &str) -> String {
    let words: Vec<&str> = name
        .split(['-', '_', ' ', '.'])
        .filter(|w| !w.is_empty())
        .collect();
    let letters: String = match words.as_slice() {
        [] => "F".into(),
        [one] => one.chars().take(2).collect(),
        [first, second, ..] => first
            .chars()
            .take(1)
            .chain(second.chars().take(1))
            .collect(),
    };
    letters.to_uppercase()
}

/// What a project chose for its look in its `.atelier` folder.
#[derive(Clone, Default)]
struct ProjectLook {
    /// `"color": "#3F7FE0"` of `.atelier/config.json`.
    color: Option<[u8; 3]>,
    /// The address of `.atelier/icon.svg` or `.atelier/icon.png`, for the image loaders.
    icon: Option<String>,
}

/// The look of each project, and when it was read.
static PROJECT_LOOKS: Mutex<Option<HashMap<PathBuf, (Instant, ProjectLook)>>> = Mutex::new(None);

/// Asked every frame: the folder is read once a second at most, so a color written by hand or an
/// icon dropped in `.atelier` shows without reopening the project.
fn project_look(path: &Path) -> ProjectLook {
    const KEPT: Duration = Duration::from_secs(1);
    let mut read = PROJECT_LOOKS.lock().unwrap_or_else(|e| e.into_inner());
    let read = read.get_or_insert_with(HashMap::new);
    match read.get(path) {
        Some((at, look)) if at.elapsed() < KEPT => look.clone(),
        _ => {
            let look = ProjectLook {
                color: crate::atelier::color(path),
                icon: crate::atelier::icon(path).map(|file| icon_uri(&file)),
            };
            read.insert(path.to_path_buf(), (Instant::now(), look.clone()));
            look
        }
    }
}

fn icon_uri(file: &Path) -> String {
    let file = project::simplify(file).display().to_string();
    format!("file://{}", file.replace('\\', "/"))
}

/// The look of a project changed here: read again, and its icon drawn again.
fn forget_project_look(ctx: &egui::Context, path: &Path) {
    let folder = crate::atelier::dir(path);
    for name in crate::atelier::ICONS {
        ctx.forget_image(&icon_uri(&folder.join(name)));
    }
    let mut read = PROJECT_LOOKS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(read) = read.as_mut() {
        read.remove(path);
    }
}

/// The color of a project: the one it chose, else one picked from its name.
fn project_color(path: &Path) -> Color32 {
    if let Some([r, g, b]) = project_look(path).color {
        return Color32::from_rgb(r, g, b);
    }
    let hash = project::display_name(path)
        .bytes()
        .fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    PROJECT_COLORS[hash as usize % PROJECT_COLORS.len()]
}

/// The badge of a project: its icon when it has one, else its initials on `color`.
fn paint_project_badge(
    ui: &egui::Ui,
    path: &Path,
    name: &str,
    badge: Rect,
    radius: f32,
    font: f32,
    color: Color32,
) {
    if let Some(icon) = project_look(path).icon {
        let image = egui::Image::new(icon).corner_radius(radius);
        // Fitted in the badge with its proportions, whatever its size. A file that is not a
        // picture leaves the initials.
        if let Ok(texture) = image.load_for_size(ui.ctx(), badge.size()) {
            let size = texture.size().filter(|size| size.x > 0.0 && size.y > 0.0);
            let fitted = size.map_or(badge, |size| {
                let scale = (badge.width() / size.x).min(badge.height() / size.y);
                Rect::from_center_size(badge.center(), size * scale)
            });
            image.paint_at(ui, fitted);
            return;
        }
    }
    ui.painter().rect_filled(badge, radius, color);
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        initials(name),
        ui::semibold(font),
        Color32::WHITE,
    );
}

fn ago(at: Instant) -> String {
    match at.elapsed().as_secs() {
        0..60 => tr!("just_now").into(),
        s @ 60..3600 => trf!("min_ago", s = s / 60),
        s => trf!("h_ago", s = s / 3600),
    }
}

/// Icon of a main menu item, or an empty space as wide for an item without one, so that the
/// labels line up.
fn menu_icon(ui: &egui::Ui, name: &str) -> egui::Image<'static> {
    if name.is_empty() {
        ui::icon(ui, "menu").tint(Color32::TRANSPARENT)
    } else {
        ui::icon(ui, name)
    }
}

/// A title of the spread main menu opens its dropdown as soon as the pointer is on it, without
/// a click, as in IntelliJ.
fn open_on_hover(ui: &egui::Ui, title: &egui::Response) {
    let id = egui::Popup::default_response_id(title);
    if title.hovered() && !egui::Popup::is_id_open(ui.ctx(), id) {
        egui::Popup::open_id(ui.ctx(), id);
        ui.ctx().request_repaint();
    }
}

/// Dropdowns of the main menu, shaped by the `menu` component of the theme as the context
/// menus are (`ui::menu_entry`): the margin, the height, corners and hover of the items, the
/// separators. Their corners and shadow come with the style of the window (`ui::install`).
fn menu_popup_style(t: ui::Theme) -> impl Fn(&mut egui::Style) + Send + Sync + 'static {
    move |style: &mut egui::Style| {
        egui::containers::menu::menu_style(style);
        let menu = t.components.menu;
        let hover = t.paint(menu.item_hover);
        style.spacing.menu_margin = Margin::same(ui::points(menu.margin).min(127) as i8);
        style.spacing.button_padding = vec2(6.0, 5.0);
        style.spacing.interact_size.y = menu.item_height;
        style.spacing.icon_spacing = 8.0;
        style.spacing.item_spacing.x = 8.0;
        let widgets = &mut style.visuals.widgets;
        widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, t.paint(menu.separator));
        for state in [&mut widgets.hovered, &mut widgets.open, &mut widgets.active] {
            state.weak_bg_fill = hover;
            state.bg_fill = hover;
            state.corner_radius = ui::points(menu.item_radius).into();
            state.expansion = 0.0;
        }
    }
}

impl Ide {
    /// Writes what this window changed in the settings, keeping what the other windows wrote.
    pub(super) fn persist_settings(&mut self) -> anyhow::Result<()> {
        let mine = serde_json::to_value(&self.settings)?;
        let path = settings_path();
        let mut file = fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        merge_settings(&mut file, &mine, &self.settings_base);
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let temporary = path.with_extension("json.tmp");
        fs::write(&temporary, serde_json::to_string_pretty(&file)?)?;
        fs::rename(&temporary, &path)?;
        self.settings_base = mine;
        Ok(())
    }

    fn blank(root: PathBuf, settings: Settings, reload: Option<Arc<AtomicBool>>) -> Self {
        let builtins = builtin::all();
        // The tool windows have an action of the keymap each.
        crate::keymap::register_tools(
            [&PROJECT_TOOL, &TERMINAL_TOOL, &NOTIFICATIONS_TOOL]
                .into_iter()
                .chain(builtins.iter().flat_map(|p| p.tool_windows())),
        );
        crate::keymap::set(&settings.keymap);
        let (plugins, plugin_errors) = plugins::load(&root);
        let draft = Draft::of(&settings);
        let repaint: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
        Self {
            languages: Arc::new(crate::languages::Service::new(&root, repaint.clone())),
            repaint,
            problems: (0, 0),
            bookmarks: bookmarks::load(&crate::cli::data_dir(), &root),
            bookmark_rev: (usize::MAX, 0),
            bookmark_dialog: None,
            nav_back: Vec::new(),
            nav_forward: Vec::new(),
            pending_nav: None,
            settings_base: serde_json::to_value(&settings).unwrap_or_default(),
            legacy_plugins: (
                settings.enabled_plugins.clone(),
                settings.disabled_builtins.clone(),
            ),
            auto_plugins: BTreeSet::new(),
            auto_checked: Instant::now(),
            project_extensions: None,
            settings,
            expanded: BTreeSet::from([root.clone()]),
            root,
            documents: Vec::new(),
            active: 0,
            tree: BTreeMap::new(),
            tree_stamps: BTreeMap::new(),
            tree_selected: None,
            tree_multi: BTreeSet::new(),
            tree_anchor: None,
            tree_drag_set: Vec::new(),
            tree_clipboard: None,
            terminals: Vec::new(),
            active_terminal: 0,
            next_pane: 0,
            drag: None,
            shells: None,
            terminal_error: String::new(),
            last_watch: Instant::now(),
            // The tests draw with the themes of Atelier, whatever the machine has.
            themes: if cfg!(test) {
                theme::Themes::builtin()
            } else {
                theme::Themes::load(&theme::dir())
            },
            last_theme_check: Instant::now(),
            theme_now: ui::theme_by_index(0),
            system_dark: None,
            disk_watch: disk_watch::Watch::default(),
            extensions_job: None,
            languages_key: None,
            show_terminal: false,
            show_project: true,
            main_menu_open: false,
            main_menu_popup: false,
            show_notifications: false,
            show_settings: false,
            show_projects: false,
            projects_filter: String::new(),
            start_screen: false,
            new_project: None,
            window: None,
            pending_start: None,
            open_paths: Vec::new(),
            settings_page: Page::Appearance,
            settings_draft: draft.clone(),
            settings_original: draft,
            settings_filter: String::new(),
            fonts_page: Default::default(),
            run_tools: Vec::new(),
            settings_fresh: false,
            reformat_dialog: None,
            reformat_choice: Default::default(),
            project_structure: None,
            plugin_filter: String::new(),
            zoom_hint: None,
            plugin_selected: None,
            plugin_tab: 0,
            plugin_catalog: Default::default(),
            show_palette: false,
            window_title: String::new(),
            mcp_offer: None,
            cli: None,
            graph: crate::graph::Service::default(),
            palette_mode: PaletteMode::Everywhere,
            run_configs: Default::default(),
            run_panes: std::collections::HashMap::new(),
            plugin_services: Vec::new(),
            run_dialog: None,
            symbol_index: symbols::Index::default(),
            recent_files: Vec::new(),
            show_new_file: false,
            find: crate::find::Find::default(),
            find_request: None,
            palette_query: String::new(),
            palette_index: 0,
            file_index: file_index::Index::default(),
            palette_cache: None,
            palette_text: None,
            switcher: None,
            groups: Vec::new(),
            editor_layout: crate::terminal_layout::Node::Leaf(groups::MAIN),
            group_count: 0,
            windows: Vec::new(),
            window_count: 0,
            terminal_windows: Vec::new(),
            tab_drag: None,
            drop_targets: std::collections::HashMap::new(),
            viewport_origins: std::collections::HashMap::new(),
            cross_drop: None,
            attach_requests: Vec::new(),
            main_bar: None,
            comparison: None,
            inspection: None,
            commit_checks: None,
            new_name: String::new(),
            tree_dialog: None,
            jump_list: Vec::new(),
            tree_drag: None,
            dragged_out: None,
            tree_drop: None,
            tree_drop_next: None,
            tree_hover: None,
            scroll_to_selected: false,
            doc_drag: None,

            #[cfg(test)]
            row_rects: Vec::new(),
            pending_copy: None,
            plugins,
            plugin_errors,
            status: tr!("ready").into(),
            logged_status: tr!("ready").into(),
            notes: Vec::new(),
            balloons: Vec::new(),
            gist: Default::default(),
            pending: None,
            project_choice: None,
            terminal_close: None,
            quit_checked: false,
            can_quit: false,
            cursor: (1, 1),
            reload,
            builtin_parents: builtins
                .iter()
                .filter_map(|p| Some((p.id(), p.parent()?)))
                .collect(),
            builtins,
            left_tool: None,
            right_tool: None,
            bottom_tool: None,
            focus: None,
            panel_rects: Vec::new(),
            stripe_drag: None,
            stripe_rects: Vec::new(),
            stripe_areas: [None; 2],
            shift_down: false,
            last_shift: None,
            editor_scroll: 0.0,
            scroll_sync: None,
            appearance: Default::default(),
        }
    }

    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        crate::highlight::preload();
        // The file of the data folder; the first time, what eframe kept before it existed.
        let mut settings: Settings = load_settings(&settings_path())
            .or_else(|| cc.storage.and_then(|s| eframe::get_value(s, "settings")))
            .unwrap_or_default();
        if settings.font_size < 10.0 {
            settings.font_size = 14.0;
        }
        match &settings.language {
            Some(language) => crate::i18n::set(language),
            None => crate::i18n::set(crate::i18n::system()),
        }
        let target = crate::cli::target();
        let reload = crate::dev::listen(&cc.egui_ctx);
        let session = crate::dev::session_path().filter(|p| reload.is_some() && p.exists());
        // Without a folder to open, the window offers to open or create one: the folder it was
        // started from (often the one of the program) is no project.
        let start_screen = target.is_none() && session.is_none();
        let root = if start_screen {
            let dir = crate::cli::data_dir();
            let _ = fs::create_dir_all(&dir);
            dir
        } else {
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
        };
        let mut ide = Self::blank(root, settings, reload);
        ide.start_screen = start_screen;
        if !start_screen {
            // The folder of a file given on the command line: read, never written.
            ide.load_project_plugins(false);
        }
        crate::window::remember_main(cc);
        ide.window = crate::window::Window::new(cc);
        if let Some(window) = &mut ide.window {
            let size = if start_screen {
                START_SCREEN_SIZE
            } else {
                crate::window::DEFAULT_SIZE
            };
            window.center(size);
        }
        if ide.settings.window_maximized && !start_screen {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        let ctx = cc.egui_ctx.clone();
        ide.repaint = Arc::new(move || ctx.request_repaint());
        ide.languages = Arc::new(crate::languages::Service::new(
            &ide.root,
            ide.repaint.clone(),
        ));
        egui_extras::install_image_loaders(&cc.egui_ctx);
        // The badges of a README: SVG pictures of the web whose address does not end in `.svg`.
        cc.egui_ctx.add_image_loader(Arc::new(
            crate::plugins::builtins::markdown::remote_svg::RemoteSvg::default(),
        ));
        ide.sync_in(&cc.egui_ctx);
        ide.gist_start(&cc.egui_ctx);
        // `atelier <folder|file>`: a folder is the project, a file opens in the current one.
        if let Some(path) = target.clone().filter(|p| p.is_dir()) {
            ide.switch_project(path);
        }
        if let Some(path) = session {
            ide.restore_session(&path);
        }
        if let Some(file) = target.filter(|p| p.is_file()) {
            ide.open_file(file);
        }
        ide.cli = crate::cli::serve(&ide.root, ide.repaint.clone());
        if !start_screen {
            ide.graph.set_root(&ide.root, ide.repaint.clone());
        }
        crate::stats::start();
        ide.apply_theme(&cc.egui_ctx);
        if let Some(line) = crate::crash::previous() {
            ide.push_note(
                tr!("crash.previous_title"),
                trf!(
                    "crash.previous",
                    line = line,
                    path = crate::crash::crash_log().display()
                ),
                true,
                true,
            );
        }
        ide
    }

    /// Opens what another `atelier` process asked for, and brings the window forward.
    fn serve_command_line(&mut self, ctx: &egui::Context) {
        let in_front = ctx.input(|i| i.focused);
        let requests = match &mut self.cli {
            Some(server) => {
                server.update(&self.root, in_front);
                server.poll()
            }
            None => return,
        };
        for path in requests {
            if self.start_screen {
                // The window had no project: what it is given becomes it.
                let project = if path.is_dir() {
                    Some(path.clone())
                } else {
                    path.parent().map(Path::to_path_buf)
                };
                if let Some(project) = project {
                    self.leave_start_screen(ctx, project);
                }
                if path.is_file() {
                    self.open_file(path);
                }
            } else if path.is_dir() {
                self.open_project(path);
            } else {
                self.open_file(path);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
    }

    fn apply_theme(&mut self, ctx: &egui::Context) {
        self.system_dark = system_dark(ctx);
        self.theme_now = self.themes.resolve(&self.wanted_theme(), self.system_dark);
        ui::set_fonts(ctx, &self.settings.fonts.with_theme(&self.theme_now));
        ui::install(ctx, self.theme_now, self.settings.font_size);
    }

    /// Follows what changes the theme from outside: the system going dark or light, and the
    /// theme files of the user, read again when one is written, added or removed.
    fn follow_themes(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(1);
        let mut changed = system_dark(ctx) != self.system_dark;
        if self.last_theme_check.elapsed() >= EVERY {
            self.last_theme_check = Instant::now();
            if !cfg!(test) && self.themes.outdated(&theme::dir()) {
                self.reload_themes();
                changed = true;
            }
        }
        // The theme picked in the settings shows at once, and the one before comes back when
        // they are cancelled.
        changed |= self.themes.resolve(&self.wanted_theme(), self.system_dark) != self.theme_now;
        if changed {
            self.apply_theme(ctx);
        }
    }

    /// The theme to show: the one being picked while the settings are open, the one of the
    /// settings otherwise.
    fn wanted_theme(&self) -> theme::Choice {
        if self.show_settings {
            self.settings_draft.theme.clone()
        } else {
            self.settings.theme_choice()
        }
    }

    /// Reads the theme files of the user again.
    fn reload_themes(&mut self) {
        crate::icon_set::forget_theme_icons();
        self.themes = theme::Themes::load(&theme::dir());
    }

    fn theme(&self, ctx: &egui::Context) -> Theme {
        ui::theme(ctx)
    }

    fn save_session(&self, path: &Path) -> anyhow::Result<()> {
        let session = Session {
            root: self.root.clone(),
            // A diff is not a document to restore: it is opened again from Git.
            documents: self
                .documents
                .iter()
                .filter(|d| d.diff.is_none())
                .map(|d| (d.path.clone(), d.text.clone()))
                .collect(),
            active: self
                .documents
                .iter()
                .take(self.active)
                .filter(|d| d.diff.is_none())
                .count(),
            show_terminal: self.show_terminal,
            show_project: self.show_project,
            expanded: self.expanded.clone(),
            tools: self
                .all_tools()
                .into_iter()
                .filter(|t| self.tool_visible(t))
                .map(|t| t.id.to_string())
                .collect(),
        };
        fs::write(path, serde_json::to_vec(&session)?)?;
        Ok(())
    }
    fn restore_session(&mut self, path: &Path) {
        let Ok(bytes) = fs::read(path) else { return };
        let _ = fs::remove_file(path);
        let session: Session = match serde_json::from_slice(&bytes) {
            Ok(session) => session,
            Err(e) => {
                self.status = trf!("error_unreadable_reload_session", e = e);
                return;
            }
        };
        if session.root.is_dir() {
            self.switch_project(session.root);
        }
        for (path, text) in session.documents {
            let doc = match path {
                Some(path) => Document::open(path.canonicalize().unwrap_or(path)),
                None => Ok(Document::untitled()),
            };
            // A file deleted since the reload is dropped; its unsaved text is gone with it.
            if let Ok(mut doc) = doc {
                doc.text = text;
                self.documents.push(doc);
            }
        }
        self.active = session.active.min(self.documents.len().saturating_sub(1));
        self.show_terminal = session.show_terminal;
        self.show_project = session.show_project;
        if !session.expanded.is_empty() {
            self.expanded = session
                .expanded
                .into_iter()
                .map(|p| p.canonicalize().unwrap_or(p))
                .collect();
        }
        for id in &session.tools {
            if let Some(tool) = self.all_tools().into_iter().find(|t| t.id == id) {
                self.open_tool(tool);
            }
        }
        self.status = tr!("hot_reloaded").into();
    }

    /// Rounded panel floating on the window background, as in IntelliJ's Islands theme.
    fn island(&self, ctx: &egui::Context) -> egui::Frame {
        let t = self.theme(ctx);
        egui::Frame::new()
            .fill(t.island)
            .corner_radius(CornerRadius::same(ui::points(t.components.island.radius)))
            .outer_margin(Margin {
                left: 2,
                right: 3,
                top: 2,
                bottom: 3,
            })
    }

    fn report(&mut self, result: anyhow::Result<()>) -> bool {
        match result {
            Ok(()) => true,
            Err(e) => {
                self.status = trf!("error_detail", e = format!("{:#}", e));
                false
            }
        }
    }

    // ---- Notifications ------------------------------------------------------------------

    fn push_note(&mut self, title: &str, text: String, error: bool, balloon: bool) {
        self.notes.push(Note {
            title: title.into(),
            text,
            error,
            at: Instant::now(),
            action: None,
        });
        if self.notes.len() > 200 {
            self.notes.remove(0);
            self.balloons.retain(|&i| i > 0);
            for index in &mut self.balloons {
                *index -= 1;
            }
        }
        if balloon {
            self.balloons.push(self.notes.len() - 1);
        }
    }

    /// A notification with a balloon that offers `action`.
    fn push_note_action(&mut self, title: &str, text: String, action: NoteAction) {
        self.push_note(title, text, false, true);
        if let Some(note) = self.notes.last_mut() {
            note.action = Some(action);
        }
    }

    fn run_note_action(&mut self, action: NoteAction, ctx: &egui::Context) {
        match action {
            NoteAction::RestoreSettings(backup) => self.gist_undo(&backup, ctx),
        }
    }

    /// Status messages go to the notification log; errors also show a balloon.
    fn log_status(&mut self) {
        if self.status == self.logged_status {
            return;
        }
        self.logged_status = self.status.clone();
        let message = self.status.clone();
        match crate::i18n::error_message(&message) {
            Some(error) => self.push_note(tr!("error"), error.to_string(), true, true),
            None => self.push_note("Atelier IDE", message, false, false),
        }
    }

    // ---- Files and projects -------------------------------------------------------------

    fn open_file(&mut self, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        if let Some(index) = self
            .documents
            .iter()
            .position(|d| d.path.as_ref() == Some(&path))
        {
            self.active = index;
            return;
        }
        let binary = self
            .builtins
            .iter()
            .filter(|p| self.builtin_enabled(p.id()))
            .any(|p| p.opens_binary(&path));
        let opened = if binary {
            Ok(Document::binary(path))
        } else {
            Document::open_async(path)
        };
        match opened {
            Ok(doc) => {
                let read_only = doc.read_only;
                self.documents.push(doc);
                self.active = self.documents.len() - 1;
                self.status = if read_only {
                    tr!("file_opened_read_only")
                } else {
                    tr!("file_opened")
                }
                .into();
            }
            Err(e) => self.status = trf!("error_detail", e = format!("{:#}", e)),
        }
    }
    /// Once a second, reloads the unmodified documents that another program changed.
    /// Every second, asks which open files and listed folders changed on disk. The dates are
    /// read in the background (see [`disk_watch`]); the answer is acted on when it comes.
    fn watch_files(&mut self, ctx: &egui::Context) {
        const EVERY: Duration = Duration::from_secs(1);
        if let Some(changes) = self.disk_watch.take() {
            self.apply_disk_changes(changes);
        }
        if self.last_watch.elapsed() >= EVERY && !self.disk_watch.busy() {
            self.last_watch = Instant::now();
            let ask = disk_watch::Ask {
                files: (self.documents.iter())
                    .filter(|doc| !doc.dirty())
                    .filter_map(|doc| doc.disk_stamp())
                    .map(|(path, seen)| (path.to_path_buf(), seen))
                    .collect(),
                folders: (self.tree.keys())
                    .map(|dir| (dir.clone(), self.tree_stamps.get(dir).copied()))
                    .collect(),
            };
            let repaint = self.repaint.clone();
            self.disk_watch.ask(ask, move || repaint());
        }
        ctx.request_repaint_after(EVERY);
    }
    /// Reloads the unmodified documents whose file another program rewrote, and reads again
    /// the folders that gained or lost entries.
    fn apply_disk_changes(&mut self, changes: disk_watch::Changes) {
        let mut errors = Vec::new();
        for doc in &mut self.documents {
            let reported = (doc.path.as_ref()).is_some_and(|p| changes.files.contains(p));
            // The answer is a moment old (the file may have been saved since): looked at again.
            if !reported || doc.dirty() || !doc.changed_on_disk() {
                continue;
            }
            // What was there is kept before another program replaces it.
            if let Some(path) = &doc.path {
                history::record(&crate::cli::data_dir(), &self.root, path, &doc.text);
            }
            if let Err(e) = doc.reload() {
                errors.push(format!("{} : {e:#}", doc.title()));
            }
        }
        if let Some(error) = errors.first() {
            self.status = trf!("error_reloading", error = error);
        }
        self.refresh_tree(changes.folders);
    }
    /// Forgets the listing of the folders that changed on disk, so the tree reads them again:
    /// files created, deleted or renamed by the terminal, Git or any other program show up.
    fn refresh_tree(&mut self, mut stale: Vec<PathBuf>) {
        stale.retain(|dir| self.tree.contains_key(dir));
        if stale.is_empty() {
            return;
        }
        for dir in &stale {
            self.tree.remove(dir);
            self.tree_stamps.remove(dir);
        }
        // Quick-open lists the files of the project too.
        self.file_index.invalidate();
        // What disappeared leaves the selection.
        self.tree_multi.retain(|p| p.exists());
        if self.tree_selected.as_deref().is_some_and(|p| !p.exists()) {
            self.tree_selected = None;
        }
    }
    /// Collects files read in the background; a file that cannot be read is closed.
    fn poll_loading(&mut self, ctx: &egui::Context) {
        self.collect_loaded();
        if self.documents.iter().any(|d| d.loading.is_some()) {
            ctx.request_repaint_after(Duration::from_millis(16));
        }
    }
    /// Takes the files that were read since the last call; one that cannot be read is closed.
    fn collect_loaded(&mut self) {
        let mut failed = Vec::new();
        for (index, doc) in self.documents.iter_mut().enumerate() {
            if let Some(Err(e)) = doc.poll() {
                failed.push((index, trf!("error_detail", e = format!("{:#}", e))));
            }
        }
        for (index, message) in failed.into_iter().rev() {
            self.documents.remove(index);
            if self.active >= index {
                self.active = self.active.saturating_sub(1);
            }
            self.status = message;
        }
    }
    /// Waits for the answer of the disk to the last question of [`Ide::watch_files`].
    #[cfg(test)]
    fn wait_disk(&mut self) {
        if let Some(changes) = self.disk_watch.wait() {
            self.apply_disk_changes(changes);
        }
    }
    #[cfg(test)]
    fn wait_loaded(&mut self) {
        while self.documents.iter().any(|d| d.loading.is_some()) {
            for doc in &mut self.documents {
                let _ = doc.poll();
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    fn choose_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new().set_directory(&self.root).pick_file() {
            self.open_file(path);
        }
    }
    fn choose_project(&mut self, new_window: bool) {
        if let Some(path) = rfd::FileDialog::new()
            .set_directory(self.projects_folder())
            .pick_folder()
        {
            if new_window {
                self.open_window(path);
            } else {
                self.open_project(path);
            }
        }
    }
    /// Opens a project, asking first whether to replace this one or use a new window.
    fn open_project(&mut self, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        if self.start_screen {
            // Nothing to replace: no question.
            self.pending_start = Some(path);
        } else if path != self.root {
            self.project_choice = Some(path);
        }
    }
    /// The window of the start screen becomes the one of `project`.
    fn leave_start_screen(&mut self, ctx: &egui::Context, project: PathBuf) {
        self.start_screen = false;
        self.show_projects = false;
        self.switch_project(project);
        if let Some(window) = &mut self.window {
            window.center(crate::window::DEFAULT_SIZE);
        }
        if self.settings.window_maximized {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
    }
    /// Each project window is its own process, as IntelliJ on Windows.
    fn open_window(&mut self, path: PathBuf) -> bool {
        let result = std::env::current_exe().and_then(|exe| {
            // Detached: closing this window, or what started it, leaves the new one open.
            crate::window::spawn_detached(
                std::process::Command::new(exe)
                    .arg("--new-window")
                    .arg(project::simplify(&path))
                    .current_dir(project::simplify(&path))
                    .env_remove(crate::dev::CHILD_ENV)
                    .env_remove(crate::dev::SESSION_ENV),
            )
        });
        match result {
            Ok(_) => {
                self.remember(&path);
                self.status = trf!("project_opened_new_window", path = path.display());
                true
            }
            Err(e) => {
                self.status = trf!("error_cannot_open_new_window", e = e);
                false
            }
        }
    }
    /// Remembers whether the window is maximized, for the next one, and keeps its taskbar
    /// button on the monitor it is on.
    fn track_window(&mut self, ctx: &egui::Context) {
        let (maximized, minimized) =
            ctx.input(|i| (i.viewport().maximized, i.viewport().minimized));
        if !self.start_screen
            && minimized != Some(true)
            && let Some(maximized) = maximized
        {
            self.settings.window_maximized = maximized;
        }
        if let Some(wait) = self.window.as_mut().and_then(|w| w.follow_monitor()) {
            ctx.request_repaint_after(wait);
        }
    }
    /// The plugins let go of what they kept for the files that were closed (pictures,
    /// copies of the text): a big file gives its memory back when its tab closes.
    fn release_closed_files(&mut self, ctx: &egui::Context) {
        let open = self.documents.iter().filter_map(|d| d.path.as_ref());
        if open.eq(self.open_paths.iter()) {
            return;
        }
        let now: Vec<PathBuf> = self
            .documents
            .iter()
            .filter_map(|d| d.path.clone())
            .collect();
        let closed: Vec<PathBuf> = std::mem::replace(&mut self.open_paths, now)
            .into_iter()
            .filter(|p| !self.open_paths.contains(p))
            .collect();
        for path in &closed {
            for plugin in &mut self.builtins {
                plugin.file_closed(ctx, path);
            }
        }
    }
    fn remember(&mut self, path: &Path) {
        self.settings.recent.retain(|p| p != path);
        self.settings.recent.insert(0, path.to_path_buf());
        self.settings.recent.truncate(MAX_RECENT);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        self.settings.opened.insert(path.to_path_buf(), now);
        let recent = &self.settings.recent;
        self.settings.opened.retain(|p, _| recent.contains(p));
    }
    fn switch_project(&mut self, root: PathBuf) {
        self.root = root.canonicalize().unwrap_or(root);
        self.documents.clear();
        self.active = 0;
        self.tree.clear();
        self.tree_selected = None;
        self.tree_multi.clear();
        self.file_index.invalidate();
        self.expanded = BTreeSet::from([self.root.clone()]);
        self.terminals.clear();
        self.terminal_windows.clear();
        self.terminal_error.clear();
        let root = self.root.clone();
        self.remember(&root);
        (self.plugins, self.plugin_errors) = plugins::load(&self.root);
        self.load_project_plugins(true);
        self.languages = Arc::new(crate::languages::Service::new(
            &self.root,
            self.repaint.clone(),
        ));
        self.problems = (0, 0);
        self.graph.set_root(&self.root, self.repaint.clone());
        self.status = trf!("project_root", root = self.root.display());
    }
    fn new_document(&mut self) {
        self.documents.push(Document::untitled());
        self.active = self.documents.len() - 1;
    }
    fn save_document(&mut self, index: usize, save_as: bool) -> bool {
        let Some(doc) = self.documents.get(index) else {
            return true;
        };
        let path = if save_as || doc.path.is_none() {
            rfd::FileDialog::new()
                .set_directory(&self.root)
                .set_file_name(doc.title())
                .save_file()
        } else {
            doc.path.clone()
        };
        let Some(path) = path else { return false };
        let path = path.canonicalize().unwrap_or(path);
        if self
            .documents
            .iter()
            .enumerate()
            .any(|(i, d)| i != index && d.path.as_ref() == Some(&path))
        {
            self.status = tr!("file_already_open_another_tab").into();
            return false;
        }
        let result = self.documents[index].save(path.clone(), save_as);
        if self.report(result) {
            for plugin in &mut self.builtins {
                plugin.file_saved(&path);
            }
            history::record(
                &crate::cli::data_dir(),
                &self.root,
                &path,
                &self.documents[index].text,
            );
            self.tree.clear();
            self.graph.file_changed();
            self.status = tr!("saved").into();
            true
        } else {
            false
        }
    }
    fn save_all(&mut self) -> bool {
        for index in 0..self.documents.len() {
            if self.documents[index].dirty() && !self.save_document(index, false) {
                return false;
            }
        }
        true
    }
    fn request(&mut self, action: Pending) {
        // Quitting stops the programs of the terminals: asked first, then the unsaved files.
        if matches!(action, Pending::Quit) && !self.quit_checked {
            self.close_terminals(TerminalClose::Quit);
            return;
        }
        let dirty = match action {
            Pending::Close(i) => self.documents.get(i).is_some_and(Document::dirty),
            _ => self.documents.iter().any(Document::dirty),
        };
        if dirty {
            self.pending = Some(action);
        } else {
            self.perform(action);
        }
    }
    fn perform(&mut self, action: Pending) {
        match action {
            Pending::Close(index) => {
                if index < self.documents.len() {
                    self.languages
                        .close(doc_key(&self.documents[index].path, index));
                    self.documents.remove(index);
                    self.active = self
                        .active
                        .saturating_sub(usize::from(index <= self.active))
                        .min(self.documents.len().saturating_sub(1));
                }
            }
            Pending::Project(root) => self.switch_project(root),
            Pending::Quit => self.can_quit = true,
        }
    }
    fn new_pane(&mut self, shell: &Shell) -> Option<Pane> {
        let root = project::simplify(&self.root);
        let env = if self.settings.disabled_builtins.contains("runtimes") {
            Vec::new()
        } else {
            crate::plugins::builtins::runtimes::environment(&root)
        };
        match Terminal::start(&root, shell, &env) {
            Ok(mut term) => {
                term.want_focus = true;
                self.terminal_error.clear();
                self.next_pane += 1;
                Some(Pane {
                    id: self.next_pane,
                    term,
                    selection: Default::default(),
                })
            }
            Err(e) => {
                self.terminal_error =
                    trf!("cannot_start", name = shell.name, e = format!("{:#}", e));
                None
            }
        }
    }
    /// Opens a new terminal tab running `shell`, or the default shell.
    fn start_terminal(&mut self, shell: Option<Shell>) {
        // A project of a WSL distribution gets a shell inside that distribution.
        let shell = shell.unwrap_or_else(|| {
            crate::wsl::parse(&self.root)
                .map_or_else(Shell::default_shell, |w| Shell::wsl(&w.distro))
        });
        if let Some(pane) = self.new_pane(&shell) {
            self.terminals.push(TerminalTab {
                active: pane.id,
                root: Node::Leaf(pane),
                title: None,
            });
            self.active_terminal = self.terminals.len() - 1;
        }
    }
    /// Starts the active pane's shell again, in the same place; a run console runs its
    /// configuration again.
    fn restart_terminal(&mut self) {
        if self.rerun_active() {
            return;
        }
        let Some(shell) = self
            .terminals
            .get_mut(self.active_terminal)
            .and_then(|tab| tab.pane())
            .map(|pane| pane.term.shell.clone())
        else {
            return self.start_terminal(None);
        };
        if let Some(mut pane) = self.new_pane(&shell)
            && let Some(tab) = self.terminals.get_mut(self.active_terminal)
            && let Some(slot) = tab.pane()
        {
            pane.id = slot.id;
            *slot = pane;
        }
    }
    /// Splits the active pane with a new one running the same shell.
    fn split_terminal(&mut self, stacked: bool) {
        let Some(shell) = self
            .terminals
            .get_mut(self.active_terminal)
            .and_then(|tab| tab.pane())
            .map(|pane| pane.term.shell.clone())
        else {
            return;
        };
        if let Some(pane) = self.new_pane(&shell) {
            let tab = &mut self.terminals[self.active_terminal];
            let (target, new) = (tab.active, pane.id);
            if tab.root.split(&|p: &Pane| p.id == target, stacked, pane) {
                tab.active = new;
            }
        }
    }
    /// Sends the Enter that was held back when an AI was typed in a pane.
    fn release_enter(&mut self, pane: u64) {
        let found = self
            .terminals
            .iter_mut()
            .flat_map(|tab| tab.root.leaves_mut())
            .find(|p| p.id == pane);
        if let Some(pane) = found {
            let _ = pane.term.write(b"\r");
        }
    }

    /// The user started an AI in a terminal: connects it to the MCP server of the IDE if they
    /// said so before, asks if they were never asked, and lets it start in the other cases.
    fn offer_mcp(&mut self, pane: u64, agent: crate::plugins::builtins::mcp::agents::Agent) {
        use crate::plugins::builtins::mcp::agents;
        let key = format!("{}|{}", self.root.display(), agent.id());
        // Declared by the project, or by the user for every project.
        if agents::finds_server(
            agent,
            &self.root,
            crate::plugins::builtins::mcp::address().as_deref(),
        ) {
            return self.release_enter(pane);
        }
        match self.settings.mcp_choices.get(&key) {
            Some(true) => {
                self.connect_mcp(agent);
                self.release_enter(pane);
            }
            Some(false) => self.release_enter(pane),
            None => self.mcp_offer = Some((pane, agent)),
        }
    }

    fn connect_mcp(&mut self, agent: crate::plugins::builtins::mcp::agents::Agent) {
        match crate::plugins::builtins::mcp::agents::connect(
            agent,
            &self.root,
            crate::plugins::builtins::mcp::address().as_deref(),
        ) {
            Ok(_) => self.status = trf!("connected_atelier_mcp", agent = agent.name()),
            Err(e) => self.push_note("MCP", e, true, true),
        }
    }

    /// Connects `agent` for every project: the server goes in the configuration of the user,
    /// and no project gets a file.
    fn connect_mcp_everywhere(&mut self, agent: crate::plugins::builtins::mcp::agents::Agent) {
        use crate::plugins::builtins::mcp::agents;
        let written = agents::home(&self.root)
            .ok_or_else(|| tr!("mcp.home_folder_not_found").to_string())
            .and_then(|home| {
                let address = crate::plugins::builtins::mcp::address();
                agents::connect_user(agent, &home, address.as_deref())
            });
        match written {
            Ok(file) => {
                self.status = trf!(
                    "connected_atelier_mcp_everywhere",
                    agent = agent.name(),
                    file = file.display()
                )
            }
            Err(e) => self.push_note("MCP", e, true, true),
        }
    }

    /// Splits pane `target` on the side it was dropped on, with a new pane running its shell.
    fn split_terminal_at(&mut self, target: u64, stacked: bool, before: bool) {
        let Some(shell) = self
            .terminals
            .get(self.active_terminal)
            .and_then(|tab| tab.root.leaves().into_iter().find(|p| p.id == target))
            .map(|pane| pane.term.shell.clone())
        else {
            return;
        };
        if let Some(mut pane) = self.new_pane(&shell) {
            pane.term.want_focus = true;
            let new = pane.id;
            let tab = &mut self.terminals[self.active_terminal];
            if tab.root.split_with(
                &|p: &Pane| p.id == target,
                stacked,
                before,
                Node::Leaf(pane),
            ) {
                tab.active = new;
            }
        }
    }

    /// The process ids of the shells of a tab: all of them, or its active pane only.
    fn shells(tab: &TerminalTab, active_only: bool) -> Vec<u32> {
        (tab.root.leaves().iter())
            .filter(|p| !active_only || p.id == tab.active)
            .filter(|p| !p.term.exited)
            .filter_map(|p| p.term.pid())
            .collect()
    }

    /// Closes `what` now when nothing runs in its shells, or asks first.
    fn close_terminals(&mut self, what: TerminalClose) {
        let window = |id: egui::ViewportId| self.terminal_windows.iter().find(|w| w.id == id);
        let shells = match what {
            TerminalClose::Pane => (self.terminals.get(self.active_terminal))
                .map(|tab| Self::shells(tab, tab.count() > 1))
                .unwrap_or_default(),
            TerminalClose::Tab(index) => (self.terminals.get(index))
                .map(|tab| Self::shells(tab, false))
                .unwrap_or_default(),
            TerminalClose::WindowPane(id) => window(id)
                .map(|w| Self::shells(&w.tab, w.tab.count() > 1))
                .unwrap_or_default(),
            TerminalClose::Window(id) => window(id)
                .map(|w| Self::shells(&w.tab, false))
                .unwrap_or_default(),
            TerminalClose::Quit => (self.terminals.iter())
                .chain(self.terminal_windows.iter().map(|w| &w.tab))
                .flat_map(|tab| Self::shells(tab, false))
                .collect(),
        };
        let mut running = crate::stats::running_under(&shells);
        running.extend(self.runs_in(&shells));
        if running.is_empty() {
            self.close_terminals_now(what);
        } else {
            self.terminal_close = Some((what, running));
        }
    }

    fn close_terminals_now(&mut self, what: TerminalClose) {
        let window =
            |ide: &Self, id: egui::ViewportId| ide.terminal_windows.iter().position(|w| w.id == id);
        match what {
            TerminalClose::Pane => self.close_pane_now(),
            TerminalClose::Tab(index) => self.close_terminal_now(index),
            TerminalClose::WindowPane(id) => {
                if let Some(w) = window(self, id) {
                    self.window_action_now(w, terminal_windows::WindowAction::ClosePane);
                }
            }
            TerminalClose::Window(id) => {
                if let Some(w) = window(self, id) {
                    self.window_action_now(w, terminal_windows::WindowAction::Close);
                }
            }
            TerminalClose::Quit => {
                self.quit_checked = true;
                self.request(Pending::Quit);
            }
        }
    }

    /// Closes the active pane, or the tab when it is the last one, once its programs may stop.
    fn close_pane(&mut self) {
        self.close_terminals(TerminalClose::Pane);
    }

    /// Closes tab `index` of the Terminal panel, once its programs may stop.
    fn close_terminal(&mut self, index: usize) {
        self.close_terminals(TerminalClose::Tab(index));
    }

    fn close_pane_now(&mut self) {
        let index = self.active_terminal;
        match self.terminals.get_mut(index) {
            Some(tab) if tab.count() > 1 => {
                let target = tab.active;
                tab.root.remove(&|p: &Pane| p.id == target);
                if let Some(first) = tab.root.leaves_mut().into_iter().next() {
                    first.term.want_focus = true;
                    tab.active = first.id;
                }
            }
            _ => self.close_terminal_now(index),
        }
    }
    fn close_terminal_now(&mut self, index: usize) {
        if index < self.terminals.len() {
            self.terminals.remove(index);
        }
        if self.terminals.is_empty() {
            self.show_terminal = false;
        }
        self.active_terminal = self
            .active_terminal
            .min(self.terminals.len().saturating_sub(1));
    }
    fn execute(&mut self, command: &str) {
        self.set_terminal(true);
        let alive = self
            .terminals
            .get_mut(self.active_terminal)
            .and_then(|tab| tab.pane())
            .is_some_and(|pane| !pane.term.exited);
        if !alive {
            self.start_terminal(None);
        }
        if let Some(pane) = self
            .terminals
            .get_mut(self.active_terminal)
            .and_then(|tab| tab.pane())
        {
            let result = pane.term.command(command);
            self.report(result);
        }
    }
    fn run_file(&mut self) {
        let Some(doc) = self.documents.get(self.active) else {
            self.status = tr!("open_file_run").into();
            return;
        };
        if (doc.dirty() || doc.path.is_none()) && !self.save_document(self.active, false) {
            return;
        }
        let doc = &self.documents[self.active];
        let Some(path) = &doc.path else { return };
        if let Some(wsl) = crate::wsl::parse(path) {
            let language = doc.language.clone();
            return self.run_in_wsl(&language, wsl);
        }
        if matches!(doc.language.as_str(), "c" | "cpp") {
            let path = path.clone();
            return crate::languages::cpp::run_program(&path, self);
        }
        let path = path.to_string_lossy().into_owned();
        let command = match doc.language.as_str() {
            "rs" => plugins::shell_command("cargo", &["run".into()]),
            "py" => plugins::shell_command("python", &["-u".into(), path]),
            "java" => plugins::shell_command("java", &[path]),
            // The package of the file, all its files.
            "go" => match std::path::Path::new(&path).parent() {
                Some(dir) => {
                    plugins::command_in(dir, &self.root, "go", &["run".into(), ".".into()])
                }
                None => plugins::shell_command("go", &["run".into(), path]),
            },
            "js" => plugins::shell_command("node", &[path]),
            "ts" => plugins::shell_command("tsx", &[path]),
            "html" => {
                #[cfg(windows)]
                let cmd = format!("Start-Process -FilePath '{}'", path.replace('\'', "''"));
                #[cfg(target_os = "macos")]
                let cmd = plugins::shell_command("open", &[path]);
                #[cfg(all(not(windows), not(target_os = "macos")))]
                let cmd = plugins::shell_command("xdg-open", &[path]);
                cmd
            }
            _ => {
                self.status = tr!("error_type_file_cannot_run").into();
                return;
            }
        };
        self.execute(&command);
    }
    /// Runs a file of a WSL distribution in a terminal of that distribution, with Linux paths.
    fn run_in_wsl(&mut self, language: &str, file: crate::wsl::WslPath) {
        let path = file.linux.clone();
        let command = match language {
            "rs" => crate::wsl::shell_command("cargo", &["run".into()]),
            "py" => crate::wsl::shell_command("python3", &["-u".into(), path]),
            "java" => crate::wsl::shell_command("java", &[path]),
            "go" => crate::wsl::shell_command("go", &["run".into(), path]),
            "js" => crate::wsl::shell_command("node", &[path]),
            "ts" => crate::wsl::shell_command("tsx", &[path]),
            "html" => format!(
                "explorer.exe \"$(wslpath -w {})\"",
                crate::wsl::quote(&path)
            ),
            _ => {
                self.status = tr!("error_type_file_cannot_run").into();
                return;
            }
        };
        let in_wsl = self
            .terminals
            .get_mut(self.active_terminal)
            .and_then(|tab| tab.pane())
            .is_some_and(|pane| !pane.term.exited && crate::terminal::is_wsl(&pane.term.shell));
        if !in_wsl {
            self.start_terminal(Some(Shell::wsl(&file.distro)));
        }
        self.execute(&command);
    }
    /// Goes to a place chosen in the editor (Ctrl+click, Ctrl+B): `from` and `offset` are where
    /// the caret was, to come back to.
    fn go_to(&mut self, target: crate::languages::Location, from: Option<PathBuf>, offset: usize) {
        let Some(path) = target.path.clone().or_else(|| from.clone()) else {
            // An unsaved document: the place is in the active one.
            if let Some(doc) = self.documents.get_mut(self.active) {
                let range = target.range_in(&doc.text);
                doc.view.select(range.start, range.end);
            }
            return;
        };
        if let Some(from) = from {
            self.nav_back.push(NavPoint { path: from, offset });
            let excess = self.nav_back.len().saturating_sub(100);
            self.nav_back.drain(..excess);
            self.nav_forward.clear();
        }
        self.pending_nav = Some((path, NavTarget::Place(target)));
        self.apply_pending_nav();
        // A file that was not open is read in the background, and the place was only gone to a
        // few frames later. A file of code is read within a few milliseconds: the jump waits
        // that long for it. A big file, or a slow disk, is still waited for across the frames.
        let deadline = Instant::now() + JUMP_WAIT;
        while self.pending_nav.is_some() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
            self.collect_loaded();
            self.apply_pending_nav();
        }
    }

    /// Puts the caret of the active document on a 0-based line and column.
    fn go_to_line(&mut self, line: usize, column: usize) {
        let Some(doc) = self.documents.get_mut(self.active) else {
            return;
        };
        let from = doc.path.clone().map(|path| NavPoint {
            path,
            offset: doc.view.cursor,
        });
        let offset = doc.view.offset_at(&doc.text, line, column);
        doc.view.select(offset, offset);
        if let Some(from) = from {
            self.nav_back.push(from);
            self.nav_forward.clear();
        }
    }

    /// Opens the file of a pending place and selects it once the document is read.
    fn apply_pending_nav(&mut self) {
        let Some((path, target)) = self.pending_nav.clone() else {
            return;
        };
        self.open_file(path.clone());
        let canonical = path.canonicalize().unwrap_or(path);
        let Some(doc) = self
            .documents
            .iter_mut()
            .find(|d| d.path.as_ref() == Some(&canonical))
        else {
            self.pending_nav = None;
            return;
        };
        if doc.loading.is_some() {
            return;
        }
        let range = match target {
            NavTarget::Place(place) => place.range_in(&doc.text),
            NavTarget::Offset(offset) => offset.min(doc.text.len())..offset.min(doc.text.len()),
        };
        doc.view.select(range.start, range.end);
        self.pending_nav = None;
    }

    /// Back or forward through the places left by jumps.
    fn navigate_history(&mut self, back: bool) {
        let here = self.documents.get(self.active).and_then(|d| {
            Some(NavPoint {
                path: d.path.clone()?,
                offset: d.view.cursor,
            })
        });
        let (from, to) = if back {
            (&mut self.nav_back, &mut self.nav_forward)
        } else {
            (&mut self.nav_forward, &mut self.nav_back)
        };
        let Some(point) = from.pop() else {
            return;
        };
        if let Some(here) = here {
            to.push(here);
        }
        self.pending_nav = Some((point.path, NavTarget::Offset(point.offset)));
        self.apply_pending_nav();
    }

    /// Applies the changes of a refactoring to the other files, computed from their open
    /// documents' text: an open document changes as one step of its undo history (and stays to
    /// be saved), a file that is not open is written.
    fn apply_file_edits(&mut self, files: Vec<(PathBuf, Vec<crate::languages::TextEdit>)>) {
        let apply = |text: &str, edits: &[crate::languages::TextEdit]| {
            let mut new = text.to_string();
            let mut sorted: Vec<_> = edits.to_vec();
            sorted.sort_by_key(|e| std::cmp::Reverse(e.range.start));
            for edit in sorted {
                let end = edit.range.end.min(new.len());
                let start = edit.range.start.min(end);
                if new.is_char_boundary(start) && new.is_char_boundary(end) {
                    new.replace_range(start..end, &edit.new_text);
                }
            }
            new
        };
        let mut changed = 0;
        for (path, edits) in files {
            if let Some(index) = self.document_of(&path) {
                let doc = &mut self.documents[index];
                doc.view.apply_ranges(&mut doc.text, &edits);
                changed += 1;
            } else if let Ok(text) = fs::read_to_string(&path)
                && fs::write(&path, apply(&text, &edits)).is_ok()
            {
                changed += 1;
            }
        }
        self.status = trf!("renamed_other_file_s_changed", changed = changed);
    }

    /// The selection of the active document, for the find bar and the search window.
    fn selected_text(&self) -> Option<String> {
        let doc = self.documents.get(self.active)?;
        let range = doc.view.selection();
        (!range.is_empty() && range.end <= doc.text.len())
            .then(|| doc.text.get(range).map(str::to_string))
            .flatten()
    }

    fn open_palette(&mut self) {
        self.open_palette_as(PaletteMode::Everywhere);
    }

    /// Find in Files (Ctrl+Shift+F) in the popup of Search Everywhere, with the selected text.
    fn open_find_in_files(&mut self) {
        let selected = self
            .selected_text()
            .filter(|t| !t.contains('\n') && t.len() < 200);
        self.open_palette_as(PaletteMode::Text);
        if let Some(text) = selected {
            self.palette_query = text;
        }
    }

    fn open_palette_as(&mut self, mode: PaletteMode) {
        self.palette_mode = mode;
        self.show_palette = true;
        self.palette_query.clear();
        self.palette_index = 0;
        self.file_index.invalidate();
        // The files are listed while the first letters are typed, not after them.
        if mode == PaletteMode::Everywhere {
            let repaint = self.repaint.clone();
            self.file_index.refresh(&self.root, move || repaint());
        }
    }

    fn perform_action(&mut self, index: usize) {
        match index {
            0 => self.choose_project(false),
            1 => self.choose_file(),
            2 => {
                self.save_all();
            }
            3 => self.toggle_tool(&TERMINAL_TOOL),
            4 => self.open_settings(Page::Appearance),
            5 => self.open_settings(Page::Plugins),
            6 => self.run_file(),
            7 => {
                self.tree.clear();
                (self.plugins, self.plugin_errors) = plugins::load(&self.root);
            }
            8 => self.choose_project(true),
            9 => self.show_new_file = true,
            10 => self.toggle_tool(&NOTIFICATIONS_TOOL),
            11 => self.reformat_code(),
            12 => self.reformat(FormatRequest {
                imports_only: true,
                ..Default::default()
            }),
            13 => self.open_projects_page(),
            14 => self.toggle_bookmark(),
            15 => self.open_palette_as(PaletteMode::Bookmarks),
            16 => self.open_palette_as(PaletteMode::History),
            17 => self.split_to(false),
            18 => self.split_to(true),
            19 => self.close_splits(),
            20 => self.start_inspection(),
            21 => self.request_members(Members::Override),
            _ => self.request_members(Members::Implement),
        }
    }

    /// Override Methods (Ctrl+O) or Implement Methods (Ctrl+I) in the editor of the active tab.
    fn request_members(&mut self, kind: Members) {
        if let Some(doc) = self.documents.get_mut(self.active) {
            doc.view.request_members(kind);
        }
    }

    // ---- Shortcuts ----------------------------------------------------------------------

    fn shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        let command = Modifiers::COMMAND;
        // The shortcuts of the plugins first: theirs hold more keys than the ones below, which
        // would take them (Ctrl+Shift+F, Find in Files, opened the search of the file as Ctrl+F).
        self.each_builtin(|plugin, ide| plugin.shortcuts(ctx, ide));
        // The keymap: the bindings of the user, else those of IntelliJ, modifiers exactly.
        let action = |id| crate::keymap::pressed(ctx, id);
        if action("file.save_as") {
            self.save_document(self.active, true);
        }
        if action("code.reformat_file") {
            self.open_reformat_dialog();
        }
        if action("file.project_structure") {
            self.open_project_structure();
        }
        if action("code.reformat") {
            self.reformat_code();
        }
        if action("code.optimize_imports") {
            self.reformat(FormatRequest {
                imports_only: true,
                ..Default::default()
            });
        }
        if action("file.settings") {
            self.open_settings(self.settings_page);
        }
        if action("file.save") {
            self.save_document(self.active, false);
        }
        if action("navigate.back") {
            self.navigate_history(true);
        }
        if action("navigate.forward") {
            self.navigate_history(false);
        }
        if action("navigate.file") {
            self.open_palette();
        }
        if action("navigate.symbol") {
            self.open_palette_as(PaletteMode::Symbols);
        }
        if action("file.new") {
            self.new_document();
        }
        if action("file.close_tab") && !self.documents.is_empty() {
            self.request(Pending::Close(self.active));
        }
        if action("find.find") {
            let selected = self.selected_text();
            self.find.show(selected, false);
        }
        if action("find.replace") {
            let selected = self.selected_text();
            self.find.show(selected, true);
        }
        if action("find.previous") {
            self.find_request = Some(crate::find::Action::Previous);
        }
        if action("find.next") {
            self.find_request = Some(crate::find::Action::Next);
        }
        if action("ai.inline.toggle") {
            crate::features::ai::inline::toggle();
        }
        if action("bookmarks.show") {
            self.open_palette_as(PaletteMode::Bookmarks);
        }
        if action("bookmarks.toggle") {
            self.toggle_bookmark();
        }
        if action("bookmarks.describe") {
            self.describe_caret_bookmark();
        }
        if action("navigate.recent_locations") {
            self.open_palette_as(PaletteMode::Locations);
        }
        if action("navigate.find_action") {
            self.open_palette_as(PaletteMode::Actions);
        }
        if action("navigate.recent_files") {
            self.open_palette_as(PaletteMode::Recent);
        }
        if action("navigate.line") && !self.documents.is_empty() {
            self.open_palette_as(PaletteMode::Line);
        }
        if action("run.run") {
            self.run_selected();
        }
        if action("run.stop") {
            self.stop_run();
        }
        for (toggle, id, ..) in appearance::ACTIONS {
            if action(id) {
                self.toggle_appearance(ctx, toggle);
            }
        }
        // The tool windows (Alt+1…), those of the plugins too.
        for tool in self.all_tools() {
            if crate::keymap::tool_pressed(ctx, tool) {
                self.toggle_tool(tool);
            }
        }
        // Fixed keys. egui ignores extra Shift when matching logical shortcuts: most specific
        // first.
        let pressed = |modifiers, key| ctx.input_mut(|i| i.consume_key(modifiers, key));
        for (i, key) in [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ]
        .into_iter()
        .enumerate()
        {
            let number = i as u8 + 1;
            if pressed(command | Modifiers::SHIFT, key) {
                self.number_bookmark(number);
            } else if pressed(command, key) {
                self.go_to_bookmark(number);
            }
        }
        if pressed(command | Modifiers::SHIFT, Key::Tab) {
            self.switch_key(false);
        }
        if pressed(command, Key::Tab) {
            self.switch_key(true);
        }
        // Double Shift opens Search Everywhere.
        let (shift, other) = ctx.input(|i| {
            (
                i.modifiers.shift && !i.modifiers.ctrl && !i.modifiers.alt,
                // Shift itself is a key event since egui 0.37: only the other keys count.
                i.events.iter().any(|e| match e {
                    egui::Event::Key { key, .. } => {
                        !matches!(key, egui::Key::ShiftLeft | egui::Key::ShiftRight)
                    }
                    egui::Event::Text(_) => true,
                    _ => false,
                }),
            )
        });
        if other {
            self.last_shift = None;
        } else if shift && !self.shift_down {
            if self
                .last_shift
                .is_some_and(|t| t.elapsed() < Duration::from_millis(450))
            {
                self.open_palette();
                self.last_shift = None;
            } else {
                self.last_shift = Some(Instant::now());
            }
        }
        self.shift_down = shift;
    }

    // ---- Title bar ----------------------------------------------------------------------

    fn project_name(&self) -> String {
        self.root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Atelier".into())
    }

    /// The background of the whole window, under the title bar, the stripes, the status bar
    /// and the gaps between the islands: the frame color, and a glow of the project color that
    /// spreads from the top left corner, as in IntelliJ.
    fn backdrop(&self, ui: &egui::Ui) {
        /// Radii of the glow, in points.
        const SIZE: egui::Vec2 = vec2(1100.0, 560.0);
        const RINGS: u32 = 16;
        const SEGMENTS: u32 = 24;
        let rect = ui.ctx().content_rect();
        let painter = ui.painter().with_clip_rect(rect);
        painter.rect_filled(rect, 0.0, self.theme(ui.ctx()).frame);
        let color = project_color(&self.root);
        // The quarter of an ellipse centered on the corner: rings of vertices, fading outwards.
        let mut mesh = egui::Mesh::default();
        for ring in 0..=RINGS {
            let t = ring as f32 / RINGS as f32;
            let color = color.gamma_multiply(0.24 * (1.0 - t).powi(2));
            for segment in 0..=SEGMENTS {
                let angle = segment as f32 / SEGMENTS as f32 * std::f32::consts::FRAC_PI_2;
                let offset = vec2(angle.cos() * SIZE.x, angle.sin() * SIZE.y) * t;
                mesh.colored_vertex(rect.min + offset, color);
            }
        }
        let row = SEGMENTS + 1;
        for ring in 0..RINGS {
            for segment in 0..SEGMENTS {
                let (a, b) = (ring * row + segment, (ring + 1) * row + segment);
                mesh.add_triangle(a, b, b + 1);
                mesh.add_triangle(a, b + 1, a + 1);
            }
        }
        painter.add(egui::Shape::mesh(mesh));
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        if self.chrome_hidden() {
            self.bare_title_bar(ui);
            return;
        }
        egui::Panel::top("toolbar")
            .exact_size(TITLE_HEIGHT)
            .frame(egui::Frame::new())
            .show_separator_line(false)
            .show(ui, |ui| {
                ui::over_backdrop(ui);
                let bar_rect = ui.max_rect();
                // Empty areas of the bar move the window; widgets added afterwards take priority.
                let bar = ui.interact(
                    bar_rect,
                    egui::Id::unique("title_bar"),
                    Sense::click_and_drag(),
                );
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                if bar.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                } else if bar.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                let name = self.project_name();
                let color = project_color(&self.root);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // The logo lines up with the tool window icons of the stripe below it.
                    ui.add_space((STRIPE_WIDTH - 20.0) / 2.0);
                    self.main_menu(ui);
                    ui.add_space(2.0);
                    self.project_widget(ui, &name, color);
                    self.each_builtin(|plugin, ide| plugin.toolbar(ui, ide));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        self.window_controls(ui, maximized);
                        ui.add_space(6.0);
                        let tip = crate::keymap::tip(tr!("settings"), "file.settings");
                        if ui::icon_button(ui, "settings", &tip).clicked() {
                            self.open_settings(self.settings_page);
                        }
                        if ui::icon_button(ui, "search", tr!("search_everywhere_double_shift"))
                            .clicked()
                        {
                            self.open_palette();
                        }
                        ui.add_space(10.0);
                        MenuButton::from_button(
                            egui::Button::image(ui::icon(ui, "moreVertical")).frame(false),
                        )
                        .ui(ui, |ui| {
                            for (index, (label, shortcut, _)) in ACTIONS.iter().enumerate() {
                                if ui
                                    .add(
                                        egui::Button::new(label.get())
                                            .shortcut_text(crate::keymap::shortcut(shortcut)),
                                    )
                                    .clicked()
                                {
                                    self.perform_action(index);
                                    ui.close();
                                }
                            }
                        });
                        let label = self.run_label();
                        let tip = |text: String, id: &str| crate::keymap::tip(&text, id);
                        let debug = tip(trf!("debug_label", label = label), "debug.debug");
                        if ui::icon_button(ui, "debug", &debug).clicked() {
                            self.run_builtin_command(DEBUGGER, "debug");
                        }
                        if self.run_pane().is_some()
                            && ui::icon_button(ui, "stop", tr!("stop_run")).clicked()
                        {
                            self.stop_run();
                        }
                        let run = tip(trf!("run_label", label = label), "run.run");
                        if ui::icon_button(ui, "run", &run).clicked() {
                            self.run_selected();
                        }
                        self.run_widget(ui);
                    });
                });
            });
    }

    /// The title bar of a mode of View > Appearance: nothing full screen; else only what moves
    /// the window and its buttons, which it has no other way to show.
    fn bare_title_bar(&mut self, ui: &mut egui::Ui) {
        let ctx = &ui.ctx().clone();
        if self.appearance.full_screen {
            return;
        }
        egui::Panel::top("toolbar_bare")
            .exact_size(TITLE_HEIGHT)
            .frame(egui::Frame::new())
            .show_separator_line(false)
            .show(ui, |ui| {
                ui::over_backdrop(ui);
                let bar = ui.interact(
                    ui.max_rect(),
                    egui::Id::unique("title_bar_bare"),
                    Sense::click_and_drag(),
                );
                let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
                if bar.double_clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                } else if bar.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.window_controls(ui, maximized);
                });
            });
    }

    /// The logo, then the main menu button. As in IntelliJ, a click spreads the menus over the
    /// title bar (File, Edit…); they fold back once a command is chosen, on a click elsewhere
    /// or on Escape.
    fn main_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let logo = ui
            .add(
                egui::Image::new(egui::include_image!("../assets/logo/atelier.svg"))
                    .fit_to_exact_size(vec2(20.0, 20.0))
                    .sense(Sense::click()),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        let mut opened = logo.clicked() && !self.main_menu_open;
        if logo.clicked() && self.main_menu_open {
            self.main_menu_open = false;
        }
        ui.add_space(2.0);
        if !self.main_menu_open {
            if ui::icon_button(ui, "menu", tr!("main_menu")).clicked() {
                opened = true;
            }
            if opened {
                self.main_menu_open = true;
                self.main_menu_popup = false;
            }
            return;
        }
        // Menu titles styled like the other title bar controls: the theme's hover background,
        // rounded, as tall as the icon buttons.
        let t = self.theme(&ctx);
        let style = move |style: &mut egui::Style| {
            egui::containers::menu::menu_style(style);
            style.spacing.button_padding = vec2(10.0, 4.0);
            style.spacing.interact_size.y = ui::BUTTON;
            style.spacing.item_spacing.x = 2.0;
            let widgets = &mut style.visuals.widgets;
            // A veil over the bar, not a color of its own: the glow of the project shows
            // through. Clearly lighter than the bar in a dark theme, darker in a light one.
            let veil = if t.dark {
                Color32::WHITE
            } else {
                Color32::BLACK
            };
            let (hover, open) = (veil.gamma_multiply(0.12), veil.gamma_multiply(0.17));
            for (state, fill) in [
                (&mut widgets.hovered, hover),
                (&mut widgets.open, open),
                (&mut widgets.active, open),
            ] {
                state.weak_bg_fill = fill;
                state.bg_fill = fill;
                state.corner_radius = 5.into();
                state.expansion = 0.0;
            }
        };
        // The bar takes the whole width it is given: give it the width of its titles, measured
        // on the previous frame, so that the project widget and the run toolbar stay beside it.
        let width_id = egui::Id::unique("main_menu_width");
        let width = ctx
            .data(|d| d.get_temp::<f32>(width_id))
            .unwrap_or(ui.available_width())
            .min(ui.available_width());
        let bar = ui
            .allocate_ui(vec2(width, ui.available_height()), |ui| {
                egui::MenuBar::new()
                    .style(style)
                    .config(egui::containers::menu::MenuConfig::new().style(menu_popup_style(t)))
                    .ui(ui, |ui| {
                        let start = ui.cursor().min.x;
                        self.main_menu_items(ui);
                        let used = ui.cursor().min.x - start;
                        ctx.data_mut(|d| d.insert_temp(width_id, used));
                    })
            })
            .response;
        let popup = egui::Popup::is_any_open(&ctx);
        let over_bar = ctx
            .pointer_hover_pos()
            .is_some_and(|pos| bar.rect.contains(pos));
        let clicked_away = !opened && !popup && !over_bar && ctx.input(|i| i.pointer.any_pressed());
        let closed_menu = self.main_menu_popup && !popup && !over_bar;
        if clicked_away || closed_menu || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.main_menu_open = false;
        }
        self.main_menu_popup = popup;
    }

    /// The menus of the main menu, laid side by side in the title bar.
    fn main_menu_items(&mut self, ui: &mut egui::Ui) {
        // An item: its icon (none for "", the labels still line up), its label, its shortcut.
        // The shortcut ends a little before the right edge, as the icon starts after the left one.
        let item = |ui: &mut egui::Ui, icon: &str, label: &str, shortcut: &str| {
            let button = egui::Button::new((
                menu_icon(ui, icon),
                label,
                egui::Atom::grow(),
                egui::RichText::new(shortcut).weak(),
                egui::Atom::custom(egui::IdSalt::new("shortcut_gap"), vec2(2.0, 0.0)),
            ));
            ui.add(button).clicked()
        };
        // The shortcut of an action, as the keymap has it.
        let keys = crate::keymap::shortcut;
        let menu = ui.menu_button(tr!("file"), |ui| {
            ui.set_min_width(MENU_WIDTH);
            if item(ui, "add", tr!("new_file"), &keys("file.new")) {
                self.new_document();
                ui.close();
            }
            if item(ui, "file", tr!("new_file_project"), "") {
                self.show_new_file = true;
                ui.close();
            }
            ui.separator();
            if item(ui, "folder", tr!("open_file_dialog"), &keys("file.open")) {
                self.choose_file();
                ui.close();
            }
            if item(ui, "project", tr!("open_project_dialog"), "") {
                self.choose_project(false);
                ui.close();
            }
            if item(ui, "openNewTab", tr!("open_project_new_window"), "") {
                self.choose_project(true);
                ui.close();
            }
            if item(ui, "project", tr!("projects.all"), "") {
                self.open_projects_page();
                ui.close();
            }
            ui.menu_button((menu_icon(ui, "undo"), tr!("recent_projects")), |ui| {
                ui.set_min_width(MENU_WIDTH);
                for path in self.settings.recent.clone() {
                    if path != self.root
                        && item(ui, "folder", &crate::project::display_path(&path), "")
                    {
                        self.open_project(path);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if item(ui, "save", tr!("save"), &keys("file.save")) {
                self.save_document(self.active, false);
                ui.close();
            }
            if item(ui, "", tr!("save_as_dialog"), &keys("file.save_as")) {
                self.save_document(self.active, true);
                ui.close();
            }
            if item(ui, "", tr!("save_all"), "") {
                self.save_all();
                ui.close();
            }
            ui.menu_button((menu_icon(ui, "refresh"), tr!("local_history")), |ui| {
                ui.set_min_width(MENU_WIDTH);
                if item(ui, "", tr!("show_history"), "") {
                    self.open_palette_as(PaletteMode::History);
                    ui.close();
                }
                let history = crate::features::local_history::ID;
                for (label, action, command) in [
                    (
                        "local_history.project_history",
                        "local_history.show_project",
                        "project",
                    ),
                    (
                        "local_history.put_label_short",
                        "local_history.put_label",
                        "put_label",
                    ),
                ] {
                    if item(ui, "", crate::i18n::Text(label).get(), &keys(action)) {
                        self.run_builtin_command(history, command);
                        ui.close();
                    }
                }
            });
            ui.separator();
            if item(
                ui,
                "settings",
                tr!("settings_dialog"),
                &keys("file.settings"),
            ) {
                self.open_settings(self.settings_page);
                ui.close();
            }
            if item(
                ui,
                "structure",
                tr!("project_structure_dialog"),
                &keys("file.project_structure"),
            ) {
                self.open_project_structure();
                ui.close();
            }
            ui.separator();
            if item(ui, "close", tr!("exit"), "") {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                ui.close();
            }
        });
        open_on_hover(ui, &menu.response);
        let menu = ui.menu_button(tr!("edit"), |ui| {
            ui.set_min_width(MENU_WIDTH);
            if item(ui, "search", tr!("find_dialog"), &keys("find.find")) {
                let selected = self.selected_text();
                self.find.show(selected, false);
                ui.close();
            }
            if item(
                ui,
                "edit",
                tr!("rename_dialog"),
                &crate::i18n::shortcut("Shift+F6"),
            ) {
                if let Some(doc) = self.documents.get_mut(self.active) {
                    doc.view.request_rename(&doc.text);
                }
                ui.close();
            }
            if item(ui, "", tr!("replace_dialog"), &keys("find.replace")) {
                let selected = self.selected_text();
                self.find.show(selected, true);
                ui.close();
            }
            if item(
                ui,
                "search",
                tr!("search_everywhere_dialog"),
                tr!("double_shift"),
            ) {
                self.open_palette();
                ui.close();
            }
            let core: Vec<_> = self
                .builtins
                .iter()
                .filter(|p| p.core())
                .flat_map(|p| p.commands().into_iter().map(move |c| (p.id(), c)))
                .collect();
            for (plugin, command) in core {
                let (label, shortcut) = crate::keymap::command_label(plugin, &command);
                if item(ui, "", &label, &shortcut) {
                    self.run_builtin_command(plugin, command.id);
                    ui.close();
                }
            }
        });
        open_on_hover(ui, &menu.response);
        let menu = ui.menu_button(tr!("code"), |ui| {
            ui.set_min_width(MENU_WIDTH);
            if item(ui, "", tr!("reformat_code"), &keys("code.reformat")) {
                self.reformat_code();
                ui.close();
            }
            if item(ui, "", tr!("reformat_file"), &keys("code.reformat_file")) {
                self.open_reformat_dialog();
                ui.close();
            }
            if item(
                ui,
                "",
                tr!("optimize_imports"),
                &keys("code.optimize_imports"),
            ) {
                self.reformat(FormatRequest {
                    imports_only: true,
                    ..Default::default()
                });
                ui.close();
            }
            ui.separator();
            if item(
                ui,
                "",
                tr!("override_methods"),
                &keys("code.override_methods"),
            ) {
                self.request_members(Members::Override);
                ui.close();
            }
            if item(
                ui,
                "",
                tr!("implement_methods"),
                &keys("code.implement_methods"),
            ) {
                self.request_members(Members::Implement);
                ui.close();
            }
        });
        open_on_hover(ui, &menu.response);
        let menu = ui.menu_button(tr!("view"), |ui| {
            ui.set_min_width(MENU_WIDTH);
            ui.menu_button((menu_icon(ui, "editorOnly"), tr!("appearance")), |ui| {
                ui.set_min_width(MENU_WIDTH);
                for (toggle, id, _, enter, exit) in appearance::ACTIONS {
                    let label = if self.appearance_on(toggle) {
                        exit
                    } else {
                        enter
                    };
                    if item(ui, "", label.get(), &keys(id)) {
                        self.toggle_appearance(ui.ctx(), toggle);
                        ui.close();
                    }
                }
            });
            ui.menu_button((menu_icon(ui, "structure"), tr!("tool_windows")), |ui| {
                ui.set_min_width(MENU_WIDTH);
                for tool in self.all_tools() {
                    if item(
                        ui,
                        tool.icon,
                        tool.title.get(),
                        &crate::keymap::tool_shortcut(tool),
                    ) {
                        self.open_tool(tool);
                        ui.close();
                    }
                }
            });
            ui.menu_button((menu_icon(ui, "show"), tr!("theme")), |ui| {
                ui.set_min_width(MENU_WIDTH);
                let choice = self.settings.theme_choice();
                let mut picked = None;
                if ui
                    .radio(choice.follow_system, tr!("theme.follow_system"))
                    .clicked()
                {
                    picked = Some(theme::Choice {
                        follow_system: true,
                        ..choice.clone()
                    });
                }
                ui.separator();
                // A theme of Atelier opens on its color schemes; one of the user is picked as is.
                for group in self.themes.groups() {
                    let entries = || self.themes.list.iter().filter(|e| e.group == group);
                    let mut radios = |ui: &mut egui::Ui, label: fn(&theme::Entry) -> &str| {
                        for entry in entries() {
                            let current = !choice.follow_system
                                && choice.name.eq_ignore_ascii_case(&entry.name);
                            if ui.radio(current, label(entry)).clicked() {
                                picked = Some(theme::Choice {
                                    name: entry.name.clone(),
                                    follow_system: false,
                                    ..choice.clone()
                                });
                            }
                        }
                    };
                    if entries().count() > 1 {
                        ui.menu_button(group, |ui| radios(ui, |entry| &entry.scheme));
                    } else {
                        radios(ui, |entry| &entry.name);
                    }
                }
                if let Some(choice) = picked {
                    self.settings.set_theme_choice(&choice, &self.themes);
                    self.apply_theme(ui.ctx());
                    ui.close();
                }
            });
        });
        open_on_hover(ui, &menu.response);
        let menu = ui.menu_button(tr!("run"), |ui| {
            ui.set_min_width(MENU_WIDTH);
            if item(ui, "run", tr!("run_current_file"), &keys("run.run")) {
                self.run_file();
                ui.close();
            }
            if item(
                ui,
                "coverage",
                tr!("run_with_coverage"),
                &keys("run.with_coverage"),
            ) {
                self.run_builtin_command("coverage", "run");
                ui.close();
            }
            if item(ui, "", tr!("run_all_tests_with_coverage"), "") {
                self.run_builtin_command("testing", "all_coverage");
                ui.close();
            }
            if item(ui, "profiler", tr!("profile_run"), &keys("run.profile")) {
                self.run_builtin_command("profiler", "profile");
                ui.close();
            }
            for (index, (label, shortcut, command)) in DEBUG_ACTIONS.iter().enumerate() {
                // Debug goes with Run, then the breakpoint and the steps.
                if index == 1 {
                    ui.separator();
                }
                let icon = if index == 0 { "debug" } else { "" };
                if item(ui, icon, label.get(), &keys(shortcut)) {
                    self.run_builtin_command(DEBUGGER, command);
                    ui.close();
                }
            }
            ui.separator();
            self.external_commands_menu(ui);
        });
        open_on_hover(ui, &menu.response);
        // Commands of the built-in plugins, one submenu each, under Languages for the
        // language plugins and under Plugins for the others.
        let menus: Vec<_> = self
            .builtins
            .iter()
            .filter(|p| !p.core() && self.builtin_enabled(p.id()) && p.applies())
            .map(|p| (p.language(), p.id(), p.name(), p.icon(), p.commands()))
            .filter(|(_, _, _, _, commands)| !commands.is_empty())
            .collect();
        for (languages, title) in [(true, tr!("languages_menu")), (false, tr!("plugins"))] {
            let group: Vec<_> = menus.iter().filter(|m| m.0 == languages).collect();
            if group.is_empty() {
                continue;
            }
            let menu = ui.menu_button(title, |ui| {
                ui.set_min_width(MENU_WIDTH);
                for (_, plugin, name, icon, commands) in group {
                    ui.menu_button((menu_icon(ui, icon), *name), |ui| {
                        ui.set_min_width(MENU_WIDTH);
                        for command in commands {
                            let (label, shortcut) = crate::keymap::command_label(plugin, command);
                            let label = label.split_once(" : ").map_or(label.as_str(), |(_, l)| l);
                            if item(ui, "", label, &shortcut) {
                                self.run_builtin_command(plugin, command.id);
                                ui.close();
                            }
                        }
                    });
                }
            });
            open_on_hover(ui, &menu.response);
        }
        let menu = ui.menu_button(tr!("window"), |ui| {
            ui.set_min_width(MENU_WIDTH);
            if item(ui, "openNewTab", tr!("new_project_window"), "") {
                self.choose_project(true);
                ui.close();
            }
            if item(ui, "notifications", "Notifications", "") {
                self.toggle_tool(&NOTIFICATIONS_TOOL);
                ui.close();
            }
        });
        open_on_hover(ui, &menu.response);
        let menu = ui.menu_button(tr!("help"), |ui| {
            ui.set_min_width(MENU_WIDTH);
            if item(ui, "", tr!("keymap"), "") {
                self.open_settings(Page::Keymap);
                ui.close();
            }
            if item(ui, "info", tr!("about"), "") {
                self.push_note(
                    "Atelier IDE",
                    format!("Version {}", env!("CARGO_PKG_VERSION")),
                    false,
                    true,
                );
                ui.close();
            }
        });
        open_on_hover(ui, &menu.response);
    }

    fn external_commands_menu(&mut self, ui: &mut egui::Ui) {
        let mut command = None;
        let enabled: Vec<_> = self
            .plugins
            .iter()
            .filter(|p| {
                self.settings
                    .enabled_plugins
                    .contains(&self.plugin_key(&p.id))
            })
            .collect();
        if !enabled.is_empty() {
            ui.separator();
        }
        for plugin in enabled {
            for cmd in &plugin.commands {
                let shell = plugins::shell_command(&cmd.program, &cmd.args);
                if ui.button(&cmd.name).on_hover_text(&shell).clicked() {
                    command = Some(shell);
                    ui.close();
                }
            }
        }
        if let Some(command) = command {
            self.execute(&command);
        }
    }

    fn project_widget(&mut self, ui: &mut egui::Ui, name: &str, color: Color32) {
        let t = self.theme(ui.ctx());
        let galley = ui
            .painter()
            .layout_no_wrap(name.to_string(), ui::semibold(13.0), t.text);
        let size = vec2(8.0 + 20.0 + 8.0 + galley.size().x + 6.0 + 16.0 + 8.0, 28.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let fill = color.gamma_multiply(if response.hovered() { 0.42 } else { 0.3 });
        ui.painter()
            .rect_filled(rect, t.components.icon_button.radius, fill);
        let badge = Rect::from_min_size(
            pos2(rect.left() + 8.0, rect.center().y - 10.0),
            vec2(20.0, 20.0),
        );
        paint_project_badge(ui, &self.root, name, badge, 4.0, 10.5, color);
        let x = badge.right() + 8.0;
        ui.painter().galley(
            pos2(x, rect.center().y - galley.size().y / 2.0),
            galley.clone(),
            t.text,
        );
        ui::paint_icon(
            ui,
            "chevronDown",
            Rect::from_min_size(
                pos2(x + galley.size().x + 4.0, rect.center().y - 8.0),
                vec2(16.0, 16.0),
            ),
        );
        let popup = egui::Popup::menu(&response).id(egui::Id::unique("project_menu"));
        popup.show(|ui| {
            const WIDTH: f32 = 380.0;
            ui.set_width(WIDTH);
            ui::menu_begin(ui);
            ui.add_space(4.0);
            // The title starts where the badges of the projects do.
            ui.horizontal(|ui| {
                ui.add_space(PROJECT_ROW_PAD + 4.0);
                ui::section(ui, tr!("recent_projects"));
            });
            ui.add_space(4.0);
            // The same folder may be there as `\?\UNC\…` and as `\…`: once.
            let mut seen = Vec::new();
            let recent: Vec<PathBuf> = self
                .settings
                .recent
                .iter()
                .filter(|p| {
                    let key = project::simplify(p);
                    let new = !seen.contains(&key);
                    seen.push(key);
                    new
                })
                .take(10)
                .cloned()
                .collect();
            let root = project::simplify(&self.root);
            for path in recent {
                let current = project::simplify(&path) == root;
                let response = self.recent_project_row(ui, &path, current, WIDTH);
                if response.clicked() && !current {
                    self.open_project(path.clone());
                    ui.close();
                }
                response.context_menu(|ui| {
                    ui::menu_begin(ui);
                    if ui::menu_item(ui, Some("folder"), tr!("open_window"), None, false).clicked()
                    {
                        self.request(Pending::Project(path.clone()));
                        ui.close();
                    }
                    if ui::menu_item(ui, Some("openNewTab"), tr!("open_new_window"), None, false)
                        .clicked()
                    {
                        self.open_window(path.clone());
                        ui.close();
                    }
                    if ui::menu_item(ui, Some("close"), tr!("remove_from_list"), None, true)
                        .clicked()
                    {
                        self.settings.recent.retain(|p| p != &path);
                        ui.close();
                    }
                });
            }
            ui.add_space(2.0);
            ui.separator();
            if ui::menu_item(ui, Some("project"), tr!("projects.all"), None, false).clicked() {
                self.open_projects_page();
                ui.close();
            }
            if ui::menu_item(ui, Some("folder"), tr!("open_project_dialog"), None, false).clicked()
            {
                self.choose_project(false);
                ui.close();
            }
            if ui::menu_item(
                ui,
                Some("openNewTab"),
                tr!("open_new_window_dialog"),
                None,
                false,
            )
            .clicked()
            {
                self.choose_project(true);
                ui.close();
            }
            let git: Vec<_> = self
                .builtins
                .iter()
                .filter(|p| self.builtin_enabled(p.id()))
                .flat_map(|p| p.commands().into_iter().map(move |c| (p.id(), c)))
                .filter(|(_, c)| c.id == "git.clone")
                .collect();
            for (plugin, command) in git {
                if ui::menu_item(ui, Some("branch"), tr!("clone_git_repository"), None, false)
                    .clicked()
                {
                    self.run_builtin_command(plugin, command.id);
                    ui.close();
                }
            }
        });
    }

    /// A project of the recent list: its badge, its name and where it is, on two lines cut
    /// with `…` rather than wrapped, as in IntelliJ.
    fn recent_project_row(
        &self,
        ui: &mut egui::Ui,
        path: &Path,
        current: bool,
        width: f32,
    ) -> egui::Response {
        let t = self.theme(ui.ctx());
        let name = project::display_name(path);
        let place = project::display_path(path);
        let exists = path.is_dir();
        let (rect, response) = ui.allocate_exact_size(vec2(width, 40.0), Sense::click());
        ui::paint_row(ui, rect, current, response.hovered());
        // The background of the row (the project that is open, the one under the pointer) is
        // 4 px inside it: the badge and the text keep PROJECT_ROW_PAD from its edges, where
        // they nearly touched them.
        let badge = Rect::from_center_size(
            pos2(rect.left() + 4.0 + PROJECT_ROW_PAD + 12.0, rect.center().y),
            vec2(24.0, 24.0),
        );
        let color = if exists {
            project_color(path)
        } else {
            t.text_disabled
        };
        paint_project_badge(ui, path, &name, badge, 5.0, 10.0, color);
        let x = badge.right() + 10.0;
        let max = rect.right() - 4.0 - PROJECT_ROW_PAD - x;
        let main = if exists { t.text } else { t.text_disabled };
        let title = ui::elided(ui, &name, ui::semibold(13.0), main, max);
        ui.painter().galley(pos2(x, rect.top() + 4.0), title, main);
        let below = ui::elided(
            ui,
            &place,
            FontId::proportional(11.5),
            t.text_secondary,
            max,
        );
        ui.painter()
            .galley(pos2(x, rect.top() + 22.0), below, t.text_secondary);
        response.on_hover_text(project::simplify(path).display().to_string())
    }

    /// Run configuration widget: IntelliJ's "Current File".
    fn run_widget(&mut self, ui: &mut egui::Ui) {
        let label = self.run_label();
        // How the last run of the selected configuration went.
        let state = (self.run_configs.1.selected.clone()).and_then(|name| self.run_state(&name));
        let response = ui::icon_text_button(ui, state.map(|s| s.static_icon()), &label, true);
        if let Some(state) = state {
            response.clone().on_hover_text(state.describe());
        }
        egui::Popup::menu(&response)
            .id(egui::Id::unique("run_menu"))
            .show(|ui| {
                ui.set_min_width(220.0);
                if ui
                    .add(
                        egui::Button::new(trf!("run_label", label = label))
                            .shortcut_text(crate::keymap::shortcut("run.run")),
                    )
                    .clicked()
                {
                    self.run_selected();
                    ui.close();
                }
                if ui
                    .add(
                        egui::Button::new(trf!("debug_label", label = label))
                            .shortcut_text(crate::keymap::shortcut("debug.debug")),
                    )
                    .clicked()
                {
                    self.run_builtin_command(DEBUGGER, "debug");
                    ui.close();
                }
                if ui
                    .add(
                        egui::Button::new(trf!("run_label_with_coverage", label = label))
                            .shortcut_text(crate::keymap::shortcut("run.with_coverage")),
                    )
                    .clicked()
                {
                    self.run_builtin_command("coverage", "run");
                    ui.close();
                }
                if ui
                    .add(
                        egui::Button::new(trf!("profile_label", label = label))
                            .shortcut_text(crate::keymap::shortcut("run.profile")),
                    )
                    .clicked()
                {
                    self.run_builtin_command("profiler", "profile");
                    ui.close();
                }
                if self.run_pane().is_some()
                    && ui
                        .add(
                            egui::Button::new(tr!("stop_run"))
                                .shortcut_text(crate::keymap::shortcut("run.stop")),
                        )
                        .clicked()
                {
                    self.stop_run();
                    ui.close();
                }
                ui.separator();
                self.run_configs_menu(ui);
                self.external_commands_menu(ui);
            });
    }

    /// Minimize / maximize / close, laid out right to left. Closing goes through the
    /// regular close request, so unsaved changes are still confirmed.
    fn window_controls(&self, ui: &mut egui::Ui, maximized: bool) {
        let ctx = ui.ctx().clone();
        let size = vec2(46.0, TITLE_HEIGHT);
        ui.spacing_mut().item_spacing.x = 0.0;
        let control = |ui: &mut egui::Ui, icon: &str, close: bool, tooltip: &str| {
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            let hovered = response.hovered();
            if hovered {
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    if close {
                        CLOSE_HOVER
                    } else {
                        ui::flat_fills(ui).hover
                    },
                );
            }
            let image = if close && hovered {
                egui::Image::new(ui::icon_on_accent(icon))
            } else {
                ui::icon(ui, icon)
            };
            image
                .fit_to_exact_size(vec2(16.0, 16.0))
                .paint_at(ui, Rect::from_center_size(rect.center(), vec2(16.0, 16.0)));
            response.on_hover_text(tooltip).clicked()
        };
        if control(ui, "winClose", true, tr!("close")) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let (icon, tooltip) = if maximized {
            ("winRestore", tr!("restore"))
        } else {
            ("winMaximize", tr!("maximize"))
        };
        if control(ui, icon, false, tooltip) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        if control(ui, "winMinimize", false, tr!("minimize")) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
    }

    /// Without native decorations the OS no longer offers resize borders: emulate them.
    fn resize_edges(ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().maximized.unwrap_or(false)) {
            return;
        }
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let rect = ctx.viewport_rect();
        const EDGE: f32 = 5.0;
        let (west, east) = (pos.x - rect.left() < EDGE, rect.right() - pos.x < EDGE);
        let (north, south) = (pos.y - rect.top() < EDGE, rect.bottom() - pos.y < EDGE);
        use egui::{CursorIcon, ResizeDirection as Dir};
        let (direction, cursor) = match (north, south, west, east) {
            (true, _, true, _) => (Dir::NorthWest, CursorIcon::ResizeNorthWest),
            (true, _, _, true) => (Dir::NorthEast, CursorIcon::ResizeNorthEast),
            (_, true, true, _) => (Dir::SouthWest, CursorIcon::ResizeSouthWest),
            (_, true, _, true) => (Dir::SouthEast, CursorIcon::ResizeSouthEast),
            (true, ..) => (Dir::North, CursorIcon::ResizeNorth),
            (_, true, ..) => (Dir::South, CursorIcon::ResizeSouth),
            (_, _, true, _) => (Dir::West, CursorIcon::ResizeWest),
            (_, _, _, true) => (Dir::East, CursorIcon::ResizeEast),
            _ => return,
        };
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }

    // ---- Tool windows -------------------------------------------------------------------

    fn all_tools(&self) -> Vec<&'static ToolWindow> {
        let mut tools = vec![&PROJECT_TOOL];
        tools.extend(self.tool_windows());
        tools.extend([&TERMINAL_TOOL, &NOTIFICATIONS_TOOL]);
        tools
    }

    fn tool_visible(&self, tool: &ToolWindow) -> bool {
        (self.dock_content(self.dock_of(tool))).is_some_and(|shown| shown.id == tool.id)
    }

    /// Title row of a tool window. Returns true when its hide button was clicked.
    fn tool_header(
        &mut self,
        ui: &mut egui::Ui,
        title: &str,
        extra: impl FnOnce(&mut Self, &mut egui::Ui),
    ) -> bool {
        let mut hide = false;
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), HEADER_HEIGHT), Sense::hover());
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(rect.shrink2(vec2(8.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.spacing_mut().item_spacing.x = 2.0;
        child.add_space(4.0);
        child.label(RichText::new(title).font(ui::semibold(13.0)));
        child.add_space(8.0);
        child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            hide = ui::icon_button(ui, "hide", tr!("hide")).clicked();
            extra(self, ui);
        });
        hide
    }

    fn panel_focus(&mut self, id: Option<&'static str>, rect: Rect) {
        self.panel_rects.push((id, rect));
    }

    /// The focused tool window follows the last click, as the blue stripe button in IntelliJ.
    fn track_focus(&mut self, ctx: &egui::Context) {
        let pressed = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if let Some(pos) = pressed
            && let Some((id, _)) = self.panel_rects.iter().find(|(_, r)| r.contains(pos))
        {
            self.focus = *id;
        }
        self.panel_rects.clear();
    }

    // ---- Context graph --------------------------------------------------------------------

    /// The menu of the graph button of the project window.
    fn graph_menu(&mut self, ui: &mut egui::Ui) {
        ui::menu_begin(ui);
        ui::menu_title(ui, tr!("context_graph"));
        let status = self.graph.status();
        if !self.graph.enabled() {
            if ui::menu_item(
                ui,
                Some("refresh"),
                tr!("generate_context_graph"),
                None,
                false,
            )
            .clicked()
            {
                self.graph.enable(self.repaint.clone());
                ui.close();
            }
            ui.label(
                RichText::new(tr!("ais_read_map_project_instead"))
                    .small()
                    .color(self.theme(ui.ctx()).text_secondary),
            );
            return;
        }
        let state = if status.busy {
            tr!("updating").to_string()
        } else {
            trf!(
                "up_date_files_symbols_groups",
                files = status.files,
                symbols = status.symbols,
                groups = status.groups
            )
        };
        ui.label(
            RichText::new(state)
                .small()
                .color(self.theme(ui.ctx()).text_secondary),
        );
        if let Some(error) = &status.error {
            ui.colored_label(self.theme(ui.ctx()).error, error);
        }
        if ui::menu_item(ui, Some("editorPreview"), tr!("open_report"), None, false).clicked() {
            let report = crate::graph::folder(&self.root).join("GRAPH_REPORT.md");
            if report.exists() {
                self.open_file(report);
            }
            ui.close();
        }
        if ui::menu_item(ui, Some("refresh"), tr!("regenerate"), None, false).clicked() {
            self.graph.regenerate();
            ui.close();
        }
        if ui::menu_item(ui, Some("closeSmall"), tr!("disable"), None, false).clicked() {
            self.graph.disable();
            ui.close();
        }
    }

    /// The offer to make the graph, at the top of the project window of a repository nobody has
    /// answered for.
    fn graph_offer(&mut self, ui: &mut egui::Ui) {
        if !self.graph.should_offer() {
            return;
        }
        let t = self.theme(ui.ctx());
        egui::Frame::new()
            .fill(t.hover)
            .corner_radius(t.components.card.radius)
            .inner_margin(Margin::same(10))
            .outer_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(tr!("generate_context_graph_question")).font(ui::semibold(12.5)),
                );
                ui.label(
                    RichText::new(tr!("map_project_made_without_ai"))
                        .small()
                        .color(t.text_secondary),
                );
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui::primary_button(ui, tr!("generate")).clicked() {
                        self.graph.enable(self.repaint.clone());
                    }
                    if ui::button(ui, tr!("later")).clicked() {
                        self.graph.postpone();
                    }
                    if ui::button(ui, tr!("don_t_ask_again")).clicked() {
                        self.graph.decline();
                    }
                });
            });
    }

    // ---- Project tool window ------------------------------------------------------------

    fn left_panel(&mut self, ui: &mut egui::Ui) {
        self.dock_panel(ui, Dock::Left);
    }

    /// The project tool window: the tree of the files.
    fn project_panel(&mut self, ui: &mut egui::Ui) {
        let hide = self.tool_header(ui, tr!("project"), |ide, ui| {
            if ui::icon_button(ui, "collapseAll", tr!("collapse_all")).clicked() {
                ide.expanded = BTreeSet::from([ide.root.clone()]);
            }
            if ui::icon_button(ui, "refresh", tr!("refresh_files_plugins")).clicked() {
                ide.tree.clear();
                (ide.plugins, ide.plugin_errors) = plugins::load(&ide.root);
            }
            if ui::icon_button(ui, "add", tr!("new_file")).clicked() {
                ide.show_new_file = true;
            }
            let graph = ui::icon_button(
                ui,
                "graph",
                if ide.graph.enabled() {
                    tr!("context_graph_enabled")
                } else {
                    tr!("context_graph")
                },
            );
            egui::Popup::menu(&graph)
                .id(egui::Id::unique("graph_menu"))
                .show(|ui| ide.graph_menu(ui));
        });
        if hide {
            self.show_project = false;
        }
        self.graph_offer(ui);
        let root = self.root.clone();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let response = self.tree_row(ui, &root, true, 0);
                if response.clicked() && self.tree_click(ui.ctx(), &root, false) {
                    self.toggle_folder(&root);
                }
                self.tree_menu(&response, &root, true);
                self.tree_drag_row(ui, &response, &root, true);
                if self.expanded.contains(&root) {
                    self.tree_ui(ui, &root, 1);
                }
                ui.add_space(8.0);
                // Dragging near the top or bottom edge scrolls the tree.
                if self.tree_drag.is_some()
                    && let Some(p) = ui.ctx().pointer_interact_pos()
                {
                    let clip = ui.clip_rect();
                    let edge = 32.0;
                    let dy = if p.y < clip.top() + edge {
                        clip.top() + edge - p.y
                    } else if p.y > clip.bottom() - edge {
                        (clip.bottom() - edge) - p.y
                    } else {
                        0.0
                    };
                    if dy != 0.0 && clip.contains(p) {
                        ui.scroll_with_delta(vec2(0.0, dy * 0.6));
                        ui.ctx().request_repaint();
                    }
                }
            });
        let ctx = &ui.ctx().clone();
        self.finish_tree_drag(ctx);
        self.tree_keys(ctx);
        self.scroll_to_selected = false;
    }

    fn tool_panel(&mut self, ui: &mut egui::Ui, tool: &'static ToolWindow) {
        if self.tool_header(ui, tool.title.get(), |_, _| {}) {
            self.toggle_tool(tool);
        }
        // What the plugins run, for the Services window: they are out of reach while it draws.
        if tool.id == crate::features::services::TOOL_WINDOWS[0].id {
            self.plugin_services = (self.builtins.iter())
                .filter(|p| self.builtin_enabled(p.id()) && p.applies())
                .flat_map(|p| p.services())
                .collect();
        }
        egui::Frame::new()
            .inner_margin(Margin {
                left: 8,
                right: 8,
                top: 0,
                bottom: 6,
            })
            .show(ui, |ui| {
                self.each_builtin(|plugin, ide| {
                    if plugin.tool_windows().iter().any(|t| t.id == tool.id) {
                        plugin.tool_window(tool.id, ui, ide);
                    }
                });
            });
    }

    /// The active document when it is text, for the Structure window.
    fn outline_document(&self) -> Option<&project::Document> {
        self.documents
            .get(self.active)
            .filter(|d| d.loading.is_none() && !d.binary && d.diff.is_none())
    }

    fn toggle_folder(&mut self, path: &Path) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_path_buf());
        }
    }

    fn tree_menu(&mut self, response: &egui::Response, path: &Path, is_dir: bool) {
        /// What a plugin offers in the menu of the tree.
        struct PluginSection {
            plugin: &'static str,
            name: &'static str,
            tree: Vec<crate::plugins::builtin::Command>,
            file: Vec<crate::plugins::builtin::Command>,
        }
        response.context_menu(|ui| {
            ui::menu_begin(ui);
            let is_root = path == self.root;
            let selection: Vec<PathBuf> = self
                .tree_selection()
                .into_iter()
                .filter(|p| *p != self.root)
                .collect();
            // What the plugins offer for the selection, or for this entry alone.
            let targets: Vec<PathBuf> =
                if selection.len() > 1 && selection.iter().any(|p| p == path) {
                    selection.clone()
                } else if is_root {
                    Vec::new()
                } else {
                    vec![path.to_path_buf()]
                };
            // A section per plugin, under its name: what it does with the selected entries,
            // then with the file (the gutter commands, which act on it as the open document).
            let single_file = !is_dir && targets.len() == 1;
            let sections: Vec<PluginSection> = self
                .builtins
                .iter()
                .filter(|p| self.builtin_enabled(p.id()))
                .map(|p| PluginSection {
                    plugin: p.id(),
                    name: p.name(),
                    tree: if targets.is_empty() {
                        Vec::new()
                    } else {
                        p.tree_commands(&targets)
                    },
                    file: if single_file {
                        p.gutter_commands(path)
                    } else {
                        Vec::new()
                    },
                })
                .filter(|s| !s.tree.is_empty() || !s.file.is_empty())
                .collect();
            let tree_menu_commands = |ide: &mut Self, ui: &mut egui::Ui| {
                for section in &sections {
                    ui::menu_separator(ui);
                    ui::menu_title(ui, section.name);
                    let icon = Some(section.plugin).filter(|id| *id == "git");
                    for command in &section.tree {
                        if ui::menu_item(ui, icon, &command.label, None, false).clicked() {
                            ide.run_tree_command(section.plugin, command.id, &targets);
                            ui.close();
                        }
                    }
                    for command in &section.file {
                        if ui::menu_item(ui, icon, &command.label, None, false).clicked() {
                            ide.open_file(path.to_path_buf());
                            ide.run_builtin_command(section.plugin, command.id);
                            ui.close();
                        }
                    }
                }
            };
            if selection.len() > 1 && selection.iter().any(|p| p == path) {
                ui::menu_title(ui, &trf!("items_selected", count = selection.len()));
                if ui::menu_item(
                    ui,
                    Some("delete"),
                    tr!("delete_dialog"),
                    Some(tr!("del")),
                    true,
                )
                .clicked()
                {
                    self.tree_dialog = Some(TreeDialog::Delete(selection));
                    ui.close();
                } else if ui::menu_item(ui, None, tr!("cut"), Some("Ctrl+X"), false).clicked() {
                    self.tree_copy(ui.ctx(), true);
                    ui.close();
                } else if ui::menu_item(ui, Some("copy"), tr!("copy"), Some("Ctrl+C"), false)
                    .clicked()
                {
                    self.tree_copy(ui.ctx(), false);
                    ui.close();
                } else if ui::menu_item(ui, Some("copy"), tr!("copy_paths"), None, false).clicked()
                {
                    let paths: Vec<_> = selection
                        .iter()
                        .map(|p| project::simplify(p).display().to_string())
                        .collect();
                    ui.ctx().copy_text(paths.join("\n"));
                    ui.close();
                }
                tree_menu_commands(self, ui);
                return;
            }
            if !is_dir
                && ui::menu_item(
                    ui,
                    Some("openNewTab"),
                    tr!("open"),
                    Some(tr!("enter")),
                    false,
                )
                .clicked()
            {
                self.open_file(path.to_path_buf());
                ui.close();
            }
            let base = if is_dir {
                path
            } else {
                path.parent().unwrap_or(&self.root)
            };
            let prefix = base
                .strip_prefix(&self.root)
                .map(|p| {
                    let p = p.to_string_lossy().replace('\\', "/");
                    if p.is_empty() { p } else { format!("{p}/") }
                })
                .unwrap_or_default();
            if ui::menu_item(
                ui,
                Some("add"),
                tr!("new_file_dialog"),
                Some(&crate::keymap::shortcut("file.new")),
                false,
            )
            .clicked()
            {
                self.new_name = prefix.clone();
                self.show_new_file = true;
                ui.close();
            }
            if ui::menu_item(ui, Some("newFolder"), tr!("new_folder_dialog"), None, false).clicked()
            {
                self.tree_dialog = Some(TreeDialog::NewFolder(prefix));
                ui.close();
            }
            ui::menu_separator(ui);
            if !is_root {
                if ui::menu_item(ui, None, tr!("cut"), Some("Ctrl+X"), false).clicked() {
                    self.tree_select_only(path);
                    self.tree_copy(ui.ctx(), true);
                    ui.close();
                }
                if ui::menu_item(ui, Some("copy"), tr!("copy"), Some("Ctrl+C"), false).clicked() {
                    self.tree_select_only(path);
                    self.tree_copy(ui.ctx(), false);
                    ui.close();
                }
            }
            if ui::menu_item(ui, None, tr!("paste"), Some("Ctrl+V"), false).clicked() {
                self.tree_select_only(path);
                // The tree's own copy; a path copied elsewhere comes with Ctrl+V.
                self.tree_paste("");
                ui.close();
            }
            if !is_root {
                ui::menu_separator(ui);
                if ui::menu_item(ui, Some("edit"), tr!("rename_dialog"), Some("F2"), false)
                    .clicked()
                {
                    let name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    self.tree_dialog = Some(TreeDialog::Rename {
                        path: path.to_path_buf(),
                        name,
                    });
                    ui.close();
                }
                if ui::menu_item(
                    ui,
                    Some("delete"),
                    tr!("delete_dialog"),
                    Some(tr!("del")),
                    true,
                )
                .clicked()
                {
                    self.tree_dialog = Some(TreeDialog::Delete(vec![path.to_path_buf()]));
                    ui.close();
                }
            }
            ui::menu_separator(ui);
            if ui::menu_item(ui, Some("copy"), tr!("copy_path"), None, false).clicked() {
                ui.ctx()
                    .copy_text(project::simplify(path).display().to_string());
                ui.close();
            }
            if ui::menu_item(ui, None, tr!("copy_relative_path"), None, false).clicked() {
                let relative = path.strip_prefix(&self.root).unwrap_or(path);
                ui.ctx().copy_text(relative.display().to_string());
                ui.close();
            }
            ui::menu_separator(ui);
            if is_dir && ui::menu_item(ui, Some("info"), tr!("show_details"), None, false).clicked()
            {
                self.show_folder_details(ui.ctx(), path);
                ui.close();
            }
            if ui::menu_item(ui, Some("locate"), tr!("show_explorer"), None, false).clicked() {
                let target = project::simplify(path);
                #[cfg(windows)]
                let _ = std::process::Command::new("explorer")
                    .arg(format!("/select,{}", target.display()))
                    .spawn();
                #[cfg(not(windows))]
                let _ = std::process::Command::new("xdg-open")
                    .arg(target.parent().unwrap_or(&target))
                    .spawn();
                ui.close();
            }
            if is_dir
                && ui::menu_item(ui, Some("terminal"), tr!("open_terminal"), None, false).clicked()
            {
                let dir = project::simplify(path).display().to_string();
                let command = if cfg!(windows) {
                    format!("Set-Location -LiteralPath '{}'", dir.replace('\'', "''"))
                } else {
                    format!("cd '{}'", dir.replace('\'', "'\\''"))
                };
                self.execute(&command);
                ui.close();
            }
            tree_menu_commands(self, ui);
            if !is_dir {
                let plugins: Vec<_> = self
                    .builtins
                    .iter()
                    .filter(|p| self.builtin_enabled(p.id()))
                    .map(|p| (p.id(), p.name(), p.file_commands(path)))
                    .filter(|(_, _, commands)| !commands.is_empty())
                    .collect();
                for (plugin, name, commands) in plugins {
                    ui::menu_separator(ui);
                    ui::menu_title(ui, name);
                    for command in commands {
                        if ui::menu_item(ui, None, &command.label, None, false).clicked() {
                            self.run_file_command(plugin, command.id, path);
                            ui.close();
                        }
                    }
                }
            }
        });
    }

    /// Drag and drop of a tree row: the folder under the pointer receives the dragged entry.
    fn tree_drag_row(
        &mut self,
        ui: &egui::Ui,
        response: &egui::Response,
        entry: &Path,
        is_dir: bool,
    ) {
        if response.dragged()
            && ui.input(|i| i.pointer.is_decidedly_dragging())
            && entry != self.root
            && self.tree_drag.is_none()
        {
            // Grabbing a selected row carries the whole selection, else just that row.
            if !self.tree_is_selected(entry) {
                self.tree_select_only(entry);
            }
            self.tree_drag = Some(entry.to_path_buf());
            self.tree_drag_set = self
                .tree_selection()
                .into_iter()
                .filter(|p| *p != self.root)
                .collect();
        }
        if self.tree_drag.is_none() {
            return;
        }
        let over = ui
            .ctx()
            .pointer_interact_pos()
            .is_some_and(|p| response.rect.contains(p));
        if over {
            let dir = if is_dir { Some(entry) } else { entry.parent() };
            if let Some(dir) =
                dir.filter(|d| !self.tree_drag_set.iter().any(|from| d.starts_with(from)))
            {
                self.tree_drop_next = Some(dir.to_path_buf());
            }
        }
    }

    /// Ends a drag in the tree: moves the entry into the folder it was dropped on.
    fn finish_tree_drag(&mut self, ctx: &egui::Context) {
        // Out of the window, the drag goes on as one of the system: the desktop, a folder of
        // Explorer or a web page receives copies of the files.
        if self.tree_drag.is_some()
            && ctx.input(|i| {
                i.pointer.primary_down()
                    && i.pointer
                        .latest_pos()
                        .is_none_or(|p| !i.content_rect().contains(p))
            })
            && let Some(window) = &self.window
        {
            let mut set = std::mem::take(&mut self.tree_drag_set);
            if set.is_empty() {
                set.extend(self.tree_drag.clone());
            }
            self.tree_drag = None;
            self.tree_drop = None;
            self.tree_drop_next = None;
            self.tree_hover = None;
            if window.drag_files(&set) {
                let set = set.iter().map(|p| project::simplify(p)).collect();
                self.dragged_out = Some((set, Instant::now()));
            }
            return;
        }
        if let Some(from) = &self.tree_drag
            && let Some(pointer) = ctx.pointer_interact_pos()
        {
            let name = if self.tree_drag_set.len() > 1 {
                trf!("items", count = self.tree_drag_set.len())
            } else {
                from.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            };
            let t = self.theme(ctx);
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("tree_drag"),
            ))
            .text(
                pointer + vec2(12.0, 12.0),
                Align2::LEFT_TOP,
                name,
                FontId::proportional(13.0),
                t.text,
            );
        }
        let target = self.tree_drop_next.take();
        if self.tree_drag.is_some() {
            match (&target, &self.tree_hover) {
                (Some(dir), Some((hovered, since))) if dir == hovered => {
                    if since.elapsed() > Duration::from_millis(700) {
                        self.expanded.insert(dir.clone());
                    }
                }
                (Some(dir), _) => self.tree_hover = Some((dir.clone(), Instant::now())),
                (None, _) => self.tree_hover = None,
            }
            ctx.request_repaint_after(Duration::from_millis(100));
        } else {
            self.tree_hover = None;
        }
        if ctx.input(|i| i.pointer.any_released()) {
            if let (Some(grabbed), Some(to)) = (self.tree_drag.take(), target.clone()) {
                let mut set = std::mem::take(&mut self.tree_drag_set);
                if set.is_empty() {
                    set.push(grabbed);
                }
                let mut moved = Vec::new();
                for from in set {
                    match project::move_into(&from, &to) {
                        Ok(new) => {
                            self.path_changed(&from, &new);
                            moved.push(new);
                        }
                        Err(e) => {
                            self.status = trf!("error_detail", e = format!("{:#}", e));
                            break;
                        }
                    }
                }
                if let [only] = &moved[..] {
                    self.status = trf!("moved", only = only.display());
                } else if moved.len() > 1 {
                    self.status = trf!("items_moved", count = moved.len());
                    self.tree_multi = moved.into_iter().collect();
                }
                if self.tree_multi.len() > 1 || !crate::i18n::is_error(&self.status) {
                    self.expanded.insert(to);
                }
            }
            self.tree_drag = None;
            self.tree_drag_set.clear();
            self.tree_drop = None;
        } else {
            self.tree_drop = target;
            if !ctx.input(|i| i.pointer.any_down()) {
                self.tree_drag = None;
            }
        }
    }

    /// A file or folder was renamed or moved: documents, tree and selection follow it.
    fn path_changed(&mut self, from: &Path, to: &Path) {
        let remap = |p: &Path| p.strip_prefix(from).ok().map(|rest| to.join(rest));
        for doc in &mut self.documents {
            if let Some(new) = doc.path.as_deref().and_then(remap) {
                doc.relocate(new);
            }
        }
        self.expanded = self
            .expanded
            .iter()
            .map(|p| remap(p).unwrap_or_else(|| p.clone()))
            .collect();
        self.tree_selected = self.tree_selected.take().map(|p| remap(&p).unwrap_or(p));
        self.tree_multi = self
            .tree_multi
            .iter()
            .map(|p| remap(p).unwrap_or_else(|| p.clone()))
            .collect();
        self.tree_anchor = self.tree_anchor.take().map(|p| remap(&p).unwrap_or(p));
        self.tree.clear();
        self.file_index.invalidate();
    }

    /// A file or folder was deleted: unmodified documents close, modified ones become untitled.
    fn path_deleted(&mut self, path: &Path) {
        let active = self.documents.get(self.active).map(|d| d.path.clone());
        for doc in &mut self.documents {
            if doc.path.as_deref().is_some_and(|p| p.starts_with(path)) && doc.dirty() {
                doc.path = None;
            }
        }
        self.documents
            .retain(|d| !d.path.as_deref().is_some_and(|p| p.starts_with(path)));
        self.active = match active {
            Some(Some(p)) => self
                .documents
                .iter()
                .position(|d| d.path.as_ref() == Some(&p)),
            _ => None,
        }
        .unwrap_or_else(|| self.active.min(self.documents.len().saturating_sub(1)));
        self.expanded.retain(|p| !p.starts_with(path));
        if self
            .tree_selected
            .as_deref()
            .is_some_and(|p| p.starts_with(path))
        {
            self.tree_selected = None;
        }
        self.tree_multi.retain(|p| !p.starts_with(path));
        if self.tree_multi.len() < 2 {
            self.tree_multi.clear();
        }
        self.tree.clear();
        self.file_index.invalidate();
    }

    /// Selects `path` in the project view, opening its folders.
    fn reveal(&mut self, path: &Path) {
        self.show_tool(&PROJECT_TOOL);
        self.tree_select_only(path);
        self.scroll_to_selected = true;
        let mut dir = path.parent();
        while let Some(d) = dir.filter(|d| d.starts_with(&self.root)) {
            self.expanded.insert(d.to_path_buf());
            dir = d.parent();
        }
    }

    fn tree_is_selected(&self, path: &Path) -> bool {
        self.tree_selected.as_deref() == Some(path) || self.tree_multi.contains(path)
    }

    /// The selected entries, in tree order of their paths.
    fn tree_selection(&self) -> Vec<PathBuf> {
        if self.tree_multi.is_empty() {
            self.tree_selected.iter().cloned().collect()
        } else {
            self.tree_multi.iter().cloned().collect()
        }
    }

    fn tree_select_only(&mut self, path: &Path) {
        self.tree_multi.clear();
        self.tree_selected = Some(path.to_path_buf());
        self.tree_anchor = Some(path.to_path_buf());
    }

    /// Selects every row between the anchor and `to`.
    fn tree_select_range(&mut self, to: &Path) {
        let rows = self.visible_rows();
        let anchor = self
            .tree_anchor
            .clone()
            .or_else(|| self.tree_selected.clone());
        let from = anchor
            .as_ref()
            .and_then(|a| rows.iter().position(|(p, _)| p == a));
        let end = rows.iter().position(|(p, _)| p == to);
        let (Some(from), Some(end)) = (from, end) else {
            self.tree_select_only(to);
            return;
        };
        let (low, high) = (from.min(end), from.max(end));
        self.tree_multi = rows[low..=high]
            .iter()
            .map(|(p, _)| p.clone())
            .filter(|p| *p != self.root)
            .collect();
        if self.tree_anchor.is_none() {
            self.tree_anchor = anchor;
        }
        self.tree_selected = Some(to.to_path_buf());
        if self.tree_multi.len() < 2 {
            self.tree_multi.clear();
        }
    }

    /// A click (or right click) on a row. Ctrl toggles the row in the selection, Shift selects
    /// the rows from the anchor. True for a plain click, which also opens the entry.
    fn tree_click(&mut self, ctx: &egui::Context, path: &Path, secondary: bool) -> bool {
        let modifiers = ctx.input(|i| i.modifiers);
        if secondary {
            if !self.tree_is_selected(path) {
                self.tree_select_only(path);
            }
            return false;
        }
        if modifiers.command || modifiers.ctrl {
            if self.tree_multi.is_empty() {
                self.tree_multi.extend(self.tree_selected.clone());
            }
            if !self.tree_multi.remove(path) {
                self.tree_multi.insert(path.to_path_buf());
                self.tree_selected = Some(path.to_path_buf());
            } else if self.tree_selected.as_deref() == Some(path) {
                self.tree_selected = self.tree_multi.iter().next().cloned();
            }
            self.tree_anchor = Some(path.to_path_buf());
            if self.tree_multi.len() < 2 {
                self.tree_selected = self
                    .tree_multi
                    .iter()
                    .next()
                    .cloned()
                    .or(self.tree_selected.take());
                self.tree_multi.clear();
            }
            return false;
        }
        if modifiers.shift {
            self.tree_select_range(path);
            return false;
        }
        self.tree_select_only(path);
        true
    }

    /// Rows currently shown in the tree, root first.
    fn visible_rows(&self) -> Vec<(PathBuf, bool)> {
        fn walk(ide: &Ide, dir: &Path, rows: &mut Vec<(PathBuf, bool)>) {
            for (entry, is_dir) in ide.tree.get(dir).into_iter().flatten() {
                rows.push((entry.clone(), *is_dir));
                if *is_dir && ide.expanded.contains(entry) {
                    walk(ide, entry, rows);
                }
            }
        }
        let mut rows = vec![(self.root.clone(), true)];
        if self.expanded.contains(&self.root) {
            walk(self, &self.root, &mut rows);
        }
        rows
    }

    /// Arrow keys, Enter, F2 and Delete in the project view, like IntelliJ.
    fn tree_keys(&mut self, ctx: &egui::Context) {
        use egui::{Key, Modifiers};
        if self.focus != Some("project")
            || !self.show_project
            || self.tree_dialog.is_some()
            || self.show_new_file
            || self.show_palette
            || self.pending.is_some()
            || ctx.memory(|m| m.focused()).is_some()
        {
            return;
        }
        // Copy, cut and paste: egui-winit turns Ctrl+C, X and V into events of their own.
        let (copy, cut, paste) = ctx.input_mut(|i| {
            let mut found = (false, false, None);
            i.events.retain(|e| match e {
                egui::Event::Copy => {
                    found.0 = true;
                    false
                }
                egui::Event::Cut => {
                    found.1 = true;
                    false
                }
                egui::Event::Paste(text) => {
                    found.2 = Some(text.clone());
                    false
                }
                _ => true,
            });
            found.0 |= i.consume_key(Modifiers::COMMAND, Key::C);
            found.1 |= i.consume_key(Modifiers::COMMAND, Key::X);
            if i.consume_key(Modifiers::COMMAND, Key::V) && found.2.is_none() {
                found.2 = Some(String::new());
            }
            found
        });
        if copy || cut {
            self.tree_copy(ctx, cut);
            return;
        }
        if let Some(text) = paste {
            self.tree_paste(&text);
            return;
        }
        let key = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, k));
        let rows = self.visible_rows();
        let current = self
            .tree_selected
            .as_ref()
            .and_then(|s| rows.iter().position(|(p, _)| p == s));
        let mut select = None;
        let extend = |k: Key| ctx.input_mut(|i| i.consume_key(Modifiers::SHIFT, k));
        if let Some(cur) = current {
            // Shift + arrows grow the selection from the anchor.
            let target = if extend(Key::ArrowDown) {
                rows.get(cur + 1)
            } else if extend(Key::ArrowUp) {
                cur.checked_sub(1).and_then(|i| rows.get(i))
            } else {
                None
            };
            if let Some((path, _)) = target.cloned() {
                self.tree_select_range(&path);
                self.scroll_to_selected = true;
                return;
            }
        }
        if key(Key::ArrowDown) {
            select = rows.get(current.map_or(0, |i| i + 1)).map(|r| r.0.clone());
        } else if key(Key::ArrowUp) {
            select = current
                .and_then(|i| i.checked_sub(1))
                .and_then(|i| rows.get(i))
                .map(|r| r.0.clone());
        }
        if let Some((path, is_dir)) = current.map(|i| rows[i].clone()) {
            let expanded = self.expanded.contains(&path);
            if key(Key::ArrowRight) && is_dir {
                if expanded {
                    select = rows
                        .get(current.unwrap() + 1)
                        .filter(|r| r.0.parent() == Some(&path))
                        .map(|r| r.0.clone());
                } else {
                    self.expanded.insert(path.clone());
                }
            } else if key(Key::ArrowLeft) {
                if is_dir && expanded && path != self.root {
                    self.expanded.remove(&path);
                } else if let Some(parent) = path.parent().filter(|p| p.starts_with(&self.root)) {
                    select = Some(parent.to_path_buf());
                }
            } else if key(Key::Enter) {
                if is_dir {
                    self.toggle_folder(&path);
                } else {
                    self.open_file(path.clone());
                }
            } else if path != self.root && key(Key::F2) {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                self.tree_dialog = Some(TreeDialog::Rename {
                    path: path.clone(),
                    name,
                });
            } else if path != self.root && key(Key::Delete) {
                let selection: Vec<_> = self
                    .tree_selection()
                    .into_iter()
                    .filter(|p| *p != self.root)
                    .collect();
                self.tree_dialog = Some(TreeDialog::Delete(selection));
            }
        }
        if let Some(path) = select {
            self.tree_select_only(&path);
            self.scroll_to_selected = true;
        }
    }

    /// Copy or Cut in the tree: the selected entries are kept for Paste, and their paths go to
    /// the clipboard of the system as text.
    fn tree_copy(&mut self, ctx: &egui::Context, cut: bool) {
        let selection: Vec<PathBuf> = self
            .tree_selection()
            .into_iter()
            .filter(|p| *p != self.root)
            .collect();
        if selection.is_empty() {
            return;
        }
        let text: Vec<String> = selection
            .iter()
            .map(|p| project::simplify(p).display().to_string())
            .collect();
        ctx.copy_text(text.join("\n"));
        self.status = if cut {
            trf!("tree_cut", count = selection.len())
        } else {
            trf!("tree_copied", count = selection.len())
        };
        self.tree_clipboard = Some((selection, cut));
    }

    /// Paste in the tree: into the selected folder, or the folder of the selected file. What
    /// was copied or cut in the tree, else the paths of files the clipboard holds as text (one
    /// per line, as Copy as Path of the Explorer gives them).
    fn tree_paste(&mut self, clipboard: &str) {
        let target = self
            .tree_selected
            .clone()
            .unwrap_or_else(|| self.root.clone());
        let dir = if target.is_dir() {
            target
        } else {
            target
                .parent()
                .map_or_else(|| self.root.clone(), Path::to_path_buf)
        };
        let ours: Option<Vec<String>> = self.tree_clipboard.as_ref().map(|(paths, _)| {
            paths
                .iter()
                .map(|p| project::simplify(p).display().to_string())
                .collect()
        });
        // The clipboard changed since the tree copied: what it holds now wins.
        let theirs: Vec<PathBuf> = clipboard
            .lines()
            .map(|l| l.trim().trim_matches('"'))
            .filter(|l| !l.is_empty())
            .map(PathBuf::from)
            .collect();
        let (sources, cut) = match &self.tree_clipboard {
            Some((paths, cut))
                if clipboard.is_empty()
                    || ours
                        .as_ref()
                        .is_some_and(|o| o.join("\n") == clipboard.trim()) =>
            {
                (paths.clone(), *cut)
            }
            _ if !theirs.is_empty() && theirs.iter().all(|p| p.is_absolute() && p.exists()) => {
                (theirs, false)
            }
            _ => return,
        };
        let mut done = Vec::new();
        for from in &sources {
            let result = if cut {
                project::move_into(from, &dir)
            } else {
                project::copy_into(from, &dir)
            };
            match result {
                Ok(new) => {
                    if cut {
                        self.path_changed(from, &new);
                    }
                    done.push(new);
                }
                Err(e) => {
                    self.status = trf!("error_detail", e = format!("{:#}", e));
                    break;
                }
            }
        }
        if cut {
            self.tree_clipboard = None;
        }
        self.tree.clear();
        self.file_index.invalidate();
        self.expanded.insert(dir);
        if !done.is_empty() && !crate::i18n::is_error(&self.status) {
            self.status = trf!("tree_pasted", count = done.len());
        }
        match &done[..] {
            [] => {}
            [only] => self.tree_select_only(&only.clone()),
            _ => {
                self.tree_selected = done.first().cloned();
                self.tree_multi = done.into_iter().collect();
            }
        }
        self.scroll_to_selected = true;
    }

    /// Opens the details of a folder of the tree, and starts counting what it holds.
    fn show_folder_details(&mut self, ctx: &egui::Context, path: &Path) {
        let ctx = ctx.clone();
        self.tree_dialog = Some(TreeDialog::Details(folder_details::FolderDetails::start(
            path,
            move || ctx.request_repaint(),
        )));
    }

    fn tree_dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.tree_dialog.take() else {
            return;
        };
        let t = self.theme(ctx);
        let mut keep = None;
        match dialog {
            TreeDialog::NewFolder(mut name) => {
                let modal = crate::ui::modal(ctx, "new_folder").show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui::dialog_title(ui, tr!("new_folder"));
                    ui.add(
                        egui::TextEdit::singleline(&mut name)
                            .hint_text("src/module")
                            .desired_width(f32::INFINITY),
                    )
                    .request_focus();
                    ui.label(
                        RichText::new(tr!("path_relative_project"))
                            .small()
                            .color(t.text_secondary),
                    );
                    ui::dialog_buttons(ui, tr!("create"))
                });
                let (ok, cancel) = modal.inner;
                if ok {
                    match project::create_dir(&self.root, &name) {
                        Ok(path) => {
                            self.reveal(&path);
                            self.expanded.insert(path);
                            self.tree.clear();
                        }
                        Err(e) => {
                            self.status = trf!("error_detail", e = format!("{:#}", e));
                            keep = Some(TreeDialog::NewFolder(name));
                        }
                    }
                } else if !(cancel || modal.should_close()) {
                    keep = Some(TreeDialog::NewFolder(name));
                }
            }
            TreeDialog::Rename { path, mut name } => {
                let modal = crate::ui::modal(ctx, "rename").show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui::dialog_title(ui, tr!("rename"));
                    ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY))
                        .request_focus();
                    ui::dialog_buttons(ui, tr!("rename"))
                });
                let (ok, cancel) = modal.inner;
                if ok {
                    match project::rename_path(&path, &name) {
                        Ok(new) => {
                            self.path_changed(&path, &new);
                            self.reveal(&new);
                        }
                        Err(e) => {
                            self.status = trf!("error_detail", e = format!("{:#}", e));
                            keep = Some(TreeDialog::Rename { path, name });
                        }
                    }
                } else if !(cancel || modal.should_close()) {
                    keep = Some(TreeDialog::Rename { path, name });
                }
            }
            TreeDialog::Delete(paths) => {
                let modal = crate::ui::modal(ctx, "delete").show(ctx, |ui| {
                    ui.set_width(420.0);
                    ui::dialog_title(ui, tr!("delete"));
                    if let [path] = &paths[..] {
                        let what = if path.is_dir() {
                            tr!("folder_content")
                        } else {
                            tr!("this_file")
                        };
                        ui.label(trf!(
                            "delete_permanently_deletes",
                            path = path.file_name().unwrap_or_default().to_string_lossy(),
                            what = what
                        ));
                    } else {
                        ui.label(trf!(
                            "delete_these_items_content_folders",
                            count = paths.len()
                        ));
                    }
                    ui::dialog_buttons(ui, tr!("delete"))
                });
                let (ok, cancel) = modal.inner;
                if ok {
                    for path in &paths {
                        // Inside a folder that is deleted too: already gone.
                        if paths
                            .iter()
                            .any(|other| other != path && path.starts_with(other))
                        {
                            continue;
                        }
                        match project::delete_path(path) {
                            Ok(()) => self.path_deleted(path),
                            Err(e) => {
                                self.status = trf!("error_detail", e = format!("{:#}", e));
                                break;
                            }
                        }
                    }
                } else if !(cancel || modal.should_close()) {
                    keep = Some(TreeDialog::Delete(paths));
                }
            }
            TreeDialog::Details(details) => {
                let count = details.count();
                let modal = crate::ui::modal(ctx, "folder_details").show(ctx, |ui| {
                    ui.set_width(460.0);
                    // The folder and where it is, then what it holds in three cards.
                    let name = details.path.file_name().unwrap_or_default();
                    ui.label(RichText::new(name.to_string_lossy()).font(ui::semibold(15.0)));
                    let place = project::simplify(&details.path).display().to_string();
                    ui.add(
                        egui::Label::new(RichText::new(place).small().color(t.text_secondary))
                            .wrap(),
                    );
                    ui.add_space(12.0);
                    let stats = [
                        (
                            tr!("size"),
                            folder_details::size_text(count.bytes),
                            trf!(
                                "folder_details_bytes",
                                bytes = folder_details::grouped(count.bytes)
                            ),
                        ),
                        (
                            tr!("folder_details_files"),
                            folder_details::grouped(count.files),
                            String::new(),
                        ),
                        (
                            tr!("folder_details_folders"),
                            folder_details::grouped(count.folders),
                            String::new(),
                        ),
                    ];
                    ui.columns(3, |columns| {
                        for (ui, (label, value, note)) in columns.iter_mut().zip(stats) {
                            egui::Frame::new()
                                .fill(t.field)
                                .stroke(Stroke::new(1.0_f32, t.separator))
                                .corner_radius(t.components.card.radius)
                                .inner_margin(Margin::symmetric(12, 10))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.label(RichText::new(label).small().color(t.text_secondary));
                                    ui.label(RichText::new(value).font(ui::semibold(18.0)));
                                    // Even when empty: the three cards are as tall.
                                    ui.label(RichText::new(note).small().color(t.text_secondary));
                                });
                        }
                    });
                    ui.add_space(14.0);
                    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    ui.horizontal(|ui| {
                        if !count.done {
                            ui.spinner();
                            ui.label(
                                RichText::new(tr!("folder_details_counting"))
                                    .color(t.text_secondary),
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui::button(ui, tr!("close")).clicked() || escape
                        })
                        .inner
                    })
                    .inner
                });
                if !(modal.inner || modal.should_close()) {
                    keep = Some(TreeDialog::Details(details));
                }
            }
        }
        self.tree_dialog = keep;
    }

    /// The ignore file that ignores a path, as the plugins say it: the first answer.
    pub(super) fn ignored_by(&self, path: &Path) -> Option<String> {
        self.builtins
            .iter()
            .filter(|p| self.builtin_enabled(p.id()))
            .find_map(|p| p.ignored_by(path))
    }

    fn tree_ui(&mut self, ui: &mut egui::Ui, path: &Path, depth: usize) {
        if depth > 16 {
            ui.weak(tr!("maximum_depth_reached"));
            return;
        }
        if !self.tree.contains_key(path) {
            match project::children(path) {
                Ok(entries) => {
                    let entries = entries
                        .into_iter()
                        .filter_map(|p| {
                            let is_dir = p.is_dir() && !p.is_symlink();
                            (is_dir || p.is_file()).then_some((p, is_dir))
                        })
                        .collect();
                    self.tree_stamps
                        .insert(path.into(), project::modified(path));
                    self.tree.insert(path.into(), entries);
                }
                Err(e) => {
                    ui.colored_label(self.theme(ui.ctx()).error, trf!("cannot_read", e = e));
                    return;
                }
            }
        }
        let mut entries = self.tree.get(path).cloned().unwrap_or_default();
        // What an ignore file ignores can be left out, with the eye of the status bar.
        if self.settings.hide_ignored {
            entries.retain(|(entry, _)| self.ignored_by(entry).is_none());
        }
        for (entry, is_dir) in entries {
            let response = self.tree_row(ui, &entry, is_dir, depth);
            let mut plain = false;
            if response.clicked() || response.secondary_clicked() {
                plain = self.tree_click(ui.ctx(), &entry, response.secondary_clicked());
                // The keyboard goes to the tree, not to the editor.
                response.surrender_focus();
            }
            self.tree_menu(&response, &entry, is_dir);
            self.tree_drag_row(ui, &response, &entry, is_dir);
            if is_dir {
                if response.clicked() && plain {
                    self.toggle_folder(&entry);
                }
                if self.expanded.contains(&entry) {
                    self.tree_ui(ui, &entry, depth + 1);
                }
            } else if response.clicked() && plain {
                self.open_file(entry);
            }
        }
    }

    /// One explorer line: indent, chevron (folders), icon, name colored by its VCS status.
    fn tree_row(
        &mut self,
        ui: &mut egui::Ui,
        path: &Path,
        is_dir: bool,
        depth: usize,
    ) -> egui::Response {
        const INDENT: f32 = 19.0;
        let t = self.theme(ui.ctx());
        let width = ui.available_width().max(200.0);
        let (rect, response) =
            ui.allocate_exact_size(vec2(width, ui::ROW), Sense::click_and_drag());
        #[cfg(test)]
        self.row_rects.push((path.to_path_buf(), rect));
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let selected = self.tree_is_selected(path);
        if self.tree_selected.as_deref() == Some(path) && self.scroll_to_selected {
            response.scroll_to_me(None);
        }
        ui::paint_row(
            ui,
            rect,
            selected,
            response.hovered() && self.tree_drag.is_none(),
        );
        if self.tree_drag.is_some() && self.tree_drop.as_deref() == Some(path) {
            ui.painter().rect(
                rect.shrink2(vec2(4.0, 0.0)),
                4.0,
                t.selection.gamma_multiply(0.5),
                Stroke::new(1.0_f32, t.accent),
                StrokeKind::Inside,
            );
        }
        let center_y = rect.center().y;
        let mut x = rect.left() + 8.0 + depth as f32 * INDENT;
        if is_dir {
            ui::paint_chevron(ui, pos2(x + 8.0, center_y), self.expanded.contains(path));
        }
        x += 18.0;
        let icon_rect = Rect::from_min_size(pos2(x, center_y - 8.0), vec2(16.0, 16.0));
        let folder_mark = is_dir
            .then(|| {
                self.builtins
                    .iter()
                    .filter(|p| self.builtin_enabled(p.id()))
                    .find_map(|p| p.folder_mark(path))
            })
            .flatten();
        if is_dir {
            ui::paint_icon(
                ui,
                folder_mark.as_ref().map_or(
                    if self.expanded.contains(path) {
                        "folderOpen"
                    } else {
                        "folder"
                    },
                    |m| m.icon,
                ),
                icon_rect,
            );
        } else {
            egui::Image::new(self.file_icon(ui.ctx(), path)).paint_at(ui, icon_rect);
        }
        x += 22.0;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let dirty = self
            .documents
            .iter()
            .any(|d| d.path.as_deref() == Some(path) && d.dirty());
        let vcs = self
            .builtins
            .iter()
            .filter(|p| self.builtin_enabled(p.id()))
            .find_map(|p| p.file_color(path));
        // Dependencies and build output are dimmed.
        let library = path.strip_prefix(&self.root).is_ok_and(|inside| {
            inside
                .components()
                .any(|c| project::is_library(&c.as_os_str().to_string_lossy()))
        });
        let color = if dirty {
            t.modified
        } else {
            vcs.unwrap_or(if library { t.text_secondary } else { t.text })
        };
        let font = FontId::proportional(13.0);
        let mut end = ui::paint_text(ui, rect, x, &name, color, font);
        // A word of a plugin after the name (the coverage of a file or a folder).
        if let Some((label, color)) = self
            .builtins
            .iter()
            .filter(|p| self.builtin_enabled(p.id()))
            .find_map(|p| p.tree_label(path))
        {
            end = ui::paint_text(
                ui,
                rect,
                end + 8.0,
                &label,
                color,
                FontId::proportional(12.0),
            );
        }
        if let Some(mark) = &folder_mark {
            ui::paint_text(
                ui,
                rect,
                end + 8.0,
                &mark.label,
                t.text_secondary,
                FontId::proportional(12.5),
            );
        }
        if path == self.root {
            ui::paint_text(
                ui,
                rect,
                end + 8.0,
                &project::simplify(&self.root).display().to_string(),
                t.text_secondary,
                FontId::proportional(12.5),
            );
        }
        // Which ignore file ignores it, or what the folder is.
        match (self.ignored_by(path), folder_mark) {
            (Some(by), _) => response.on_hover_text(trf!("ignored_by_file", file = by)),
            (None, Some(mark)) => response.on_hover_text(mark.tooltip),
            (None, None) => response,
        }
    }

    // ---- Bottom and right tool windows --------------------------------------------------

    fn bottom_panel(&mut self, ui: &mut egui::Ui) {
        self.dock_panel(ui, Dock::Bottom);
    }

    fn terminal_panel(&mut self, ui: &mut egui::Ui) {
        if self.terminals.is_empty() && self.terminal_error.is_empty() {
            self.start_terminal(None);
        }
        let ctx = ui.ctx().clone();
        let t = self.theme(&ctx);
        let mut restart = false;
        let mut new_shell: Option<Shell> = None;
        let mut split: Option<bool> = None;
        let hide = self.tool_header(ui, "Terminal", |ide, ui| {
            if ui::icon_button(ui, "rerun", tr!("restart_shell")).clicked() {
                restart = true;
            }
            if ui::icon_button(ui, "stop", tr!("interrupt_ctrl_c")).clicked()
                && let Some(pane) = ide
                    .terminals
                    .get_mut(ide.active_terminal)
                    .and_then(|tab| tab.pane())
            {
                let result = pane.term.write(&[3]);
                ide.report(result);
            }
            if ui::icon_button(ui, "unified", tr!("split_down")).clicked() {
                split = Some(true);
            }
            if ui::icon_button(ui, "sideBySide", tr!("split_right")).clicked() {
                split = Some(false);
            }
            let plus = ui::icon_button(ui, "add", tr!("new_terminal"));
            egui::Popup::menu(&plus)
                .id(egui::Id::unique("terminal_shells"))
                .show(|ui| {
                    ui::menu_begin(ui);
                    ui::menu_title(ui, tr!("new_terminal"));
                    let shells = ide.shells.get_or_insert_with(Shell::available);
                    for shell in shells.iter() {
                        if ui::menu_item(ui, Some("terminal"), &shell.name, None, false).clicked() {
                            new_shell = Some(shell.clone());
                            ui.close();
                        }
                    }
                });
        });
        // Session tabs, next to the title.
        let top = ui.min_rect().top() + 6.0;
        let mut x = ui.min_rect().left() + 92.0;
        let limit = ui.max_rect().right() - 130.0;
        let mut select = None;
        let mut close = None;
        let mut close_pane = false;
        let mut detach: Option<usize> = None;
        let mut rerun: Option<String> = None;
        let mut tab_rects: Vec<Rect> = Vec::new();
        for (index, tab) in self.terminals.iter().enumerate() {
            // The console of a run configuration: its state before the name, Rerun after it.
            let run = self.run_of_tab(tab);
            let run_width = if run.is_some() { 42.0 } else { 0.0 };
            let galley = ui.painter().layout_no_wrap(
                tab.name().to_string(),
                FontId::proportional(12.5),
                t.text,
            );
            // What the shells of the tab and their programs use, in a cell of fixed width so that
            // the values changing never move the tabs.
            let usage = tab_usage(tab);
            let usage_width = ui
                .painter()
                .layout_no_wrap(
                    crate::stats::WIDEST_USAGE.into(),
                    FontId::proportional(11.0),
                    t.text_secondary,
                )
                .size()
                .x;
            let width = galley.size().x + 44.0 + usage_width + 8.0 + run_width;
            if x + width > limit {
                break;
            }
            let rect = Rect::from_min_size(pos2(x, top), vec2(width, 26.0));
            tab_rects.push(rect);
            let active = index == self.active_terminal;
            let response = ui.interact(
                rect,
                egui::Id::unique(("terminal_tab", index)),
                Sense::click_and_drag(),
            );
            if response.dragged() && ui.input(|i| i.pointer.is_decidedly_dragging()) {
                self.drag = Some(Drag::Tab(index));
            }
            ui::paint_tab(ui, rect, active, response.hovered());
            let name_x = rect.left() + 12.0 + if run.is_some() { 20.0 } else { 0.0 };
            let name_end = name_x + galley.size().x;
            ui.painter().galley(
                pos2(name_x, rect.center().y - galley.size().y / 2.0),
                galley,
                t.text,
            );
            if let Some((name, state)) = &run {
                let icon = pos2(rect.left() + 19.0, rect.center().y);
                run_console::paint_state(ui, icon, *state);
                ui.interact(
                    Rect::from_center_size(icon, vec2(16.0, 16.0)),
                    egui::Id::unique(("terminal_run_state", index)),
                    Sense::hover(),
                )
                .on_hover_text(state.describe());
                let button = Rect::from_center_size(
                    pos2(name_end + 13.0, rect.center().y),
                    vec2(18.0, 18.0),
                );
                let clicked = ui.interact(
                    button,
                    egui::Id::unique(("terminal_rerun", index)),
                    Sense::click(),
                );
                if clicked.hovered() {
                    ui.painter()
                        .rect_filled(button, t.components.control.radius, t.pressed);
                }
                ui::paint_icon(ui, "rerun", button.shrink(2.0));
                let tip =
                    crate::keymap::tip(&trf!("rerun_configuration", label = name), "run.rerun");
                if clicked.on_hover_text(tip).clicked() {
                    rerun = Some(name.clone());
                }
            }
            if let Some(text) = usage {
                ui.painter().text(
                    pos2(rect.right() - 30.0, rect.center().y),
                    Align2::RIGHT_CENTER,
                    text,
                    FontId::proportional(11.0),
                    t.text_secondary,
                );
            }
            let cross = Rect::from_center_size(
                pos2(rect.right() - 14.0, rect.center().y),
                vec2(18.0, 18.0),
            );
            let cross_response = ui.interact(
                cross,
                egui::Id::unique(("terminal_close", index)),
                Sense::click(),
            );
            if cross_response.hovered() {
                ui.painter()
                    .rect_filled(cross, t.components.control.radius, t.pressed);
            }
            ui.painter().text(
                cross.center(),
                Align2::CENTER_CENTER,
                "×",
                FontId::proportional(14.0),
                t.text_secondary,
            );
            if cross_response.clicked() {
                close = Some(index);
            } else if response.clicked() {
                select = Some(index);
            }
            response.context_menu(|ui| {
                ui::menu_begin(ui);
                select = Some(index);
                if ui::menu_item(ui, Some("sideBySide"), tr!("split_right"), None, false).clicked()
                {
                    split = Some(false);
                    ui.close();
                }
                if ui::menu_item(ui, Some("unified"), tr!("split_down"), None, false).clicked() {
                    split = Some(true);
                    ui.close();
                }
                if ui::menu_item(
                    ui,
                    Some("openNewTab"),
                    tr!("open_in_new_window"),
                    None,
                    false,
                )
                .clicked()
                {
                    detach = Some(index);
                    ui.close();
                }
                ui::menu_separator(ui);
                if tab.count() > 1
                    && ui::menu_item(ui, None, tr!("close_pane"), None, false).clicked()
                {
                    close_pane = true;
                    ui.close();
                }
                if ui::menu_item(ui, Some("closeSmall"), tr!("close_tab"), None, false).clicked() {
                    close = Some(index);
                    ui.close();
                }
            });
            x += width + 4.0;
        }
        if let Some(index) = select {
            self.active_terminal = index;
        }
        if let Some(name) = rerun {
            self.rerun(&name);
        }
        if let Some(index) = close {
            self.close_terminal(index);
        } else if let Some(index) = detach {
            self.detach_terminal(index, None);
            return;
        }
        if hide {
            self.show_terminal = false;
        }
        if close_pane {
            self.close_pane();
        }
        if let Some(stacked) = split {
            self.split_terminal(stacked);
        }
        if let Some(shell) = new_shell {
            self.start_terminal(Some(shell));
        }
        if restart {
            self.restart_terminal();
        }
        let root = self.root.clone();
        let ai_watch = self.builtin_enabled("mcp");
        let mut drop = None;
        if let Some(tab) = self.terminals.get_mut(self.active_terminal) {
            let out = terminal_windows::draw_panes(
                ui,
                tab,
                &mut self.drag,
                &t,
                &root,
                ai_watch,
                &self.terminal_error,
                egui::Id::unique("terminal_panel"),
            );
            drop = out.drop;
            self.panes_output(out, None);
        } else if !self.terminal_error.is_empty() {
            ui.colored_label(t.error, &self.terminal_error);
        }
        // Over the tab bar, a dragged tab is reordered and a dragged pane gets its own tab.
        let bar = Rect::from_min_max(
            pos2(ui.min_rect().left(), top - 6.0),
            pos2(ui.max_rect().right(), top + 32.0),
        );
        let pointer = ctx.pointer_interact_pos();
        let in_bar = pointer.is_some_and(|p| bar.contains(p) && drop.is_none());
        let insert = pointer
            .filter(|_| in_bar)
            .map(|p| tab_rects.iter().filter(|r| r.center().x < p.x).count());
        if let (Some(at), Some(drag)) = (insert, self.drag) {
            let x = match tab_rects.get(at) {
                Some(r) => r.left() - 2.0,
                None => tab_rects.last().map_or(bar.left(), |r| r.right() + 2.0),
            };
            let is_tab = matches!(drag, Drag::Tab(_));
            if is_tab {
                ui.painter().rect_filled(
                    Rect::from_min_size(pos2(x, top), vec2(2.0, 26.0)),
                    1.0,
                    t.accent,
                );
            } else {
                ui.painter().rect_stroke(
                    bar.shrink(2.0),
                    t.components.control.radius,
                    Stroke::new(1.5_f32, t.accent),
                    StrokeKind::Inside,
                );
            }
        }
        // Out of the window, a dragged tab or pane goes into a window of its own.
        let latest = ctx.input(|i| i.pointer.latest_pos());
        let screen = ctx.content_rect();
        let outside = latest.is_some_and(|p| !screen.shrink(2.0).contains(p));
        if self.drag.is_some()
            && outside
            && let Some(p) = latest
        {
            let rect = Rect::from_min_size(
                p.clamp(screen.min + vec2(8.0, 8.0), screen.max - vec2(230.0, 40.0)),
                vec2(220.0, 30.0),
            );
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::unique("terminal_drag_out"),
            ));
            painter.rect_filled(rect, t.components.card.radius, t.accent);
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                tr!("open_in_new_window"),
                ui::semibold(13.0),
                Color32::WHITE,
            );
        } else if let Some(drag) = self.drag
            && let Some(pointer) = pointer
        {
            // A label follows the pointer.
            let name = match drag {
                Drag::Tab(index) => self.terminals.get(index).map(|tab| tab.name().to_string()),
                Drag::Pane(id) => self
                    .terminals
                    .iter()
                    .flat_map(|tab| tab.root.leaves())
                    .find(|p| p.id == id)
                    .map(|p| p.term.shell.name.clone()),
            };
            if let Some(name) = name {
                ctx.layer_painter(egui::LayerId::new(
                    egui::Order::Tooltip,
                    egui::Id::unique("terminal_drag"),
                ))
                .text(
                    pointer + vec2(12.0, 12.0),
                    Align2::LEFT_TOP,
                    name,
                    FontId::proportional(12.5),
                    t.text,
                );
            }
        }
        if ctx.input(|i| i.pointer.any_released())
            && let Some(drag) = self.drag.take()
        {
            if outside {
                let origin = ctx.input(|i| i.viewport().inner_rect.map(|r| r.min));
                let position = origin
                    .zip(latest)
                    .map(|(o, p)| o + p.to_vec2() - vec2(40.0, 20.0));
                match drag {
                    Drag::Tab(from) => self.detach_terminal(from, position),
                    Drag::Pane(id) => {
                        // A pane alone in its tab takes the tab with it.
                        let count = self.terminals.get(self.active_terminal).map(|t| t.count());
                        if count.is_some_and(|c| c > 1) {
                            self.pane_to_tab(id);
                            self.detach_terminal(self.terminals.len() - 1, position);
                        } else {
                            self.detach_terminal(self.active_terminal, position);
                        }
                    }
                }
                return;
            }
            match (drag, drop) {
                (Drag::Tab(from), Some((target, stacked, before)))
                    if from == self.active_terminal =>
                {
                    self.split_terminal_at(target, stacked, before)
                }
                (Drag::Tab(from), Some((target, stacked, before))) => {
                    self.merge_terminal_tab(from, target, stacked, before)
                }
                (Drag::Pane(id), Some((target, stacked, before))) => {
                    self.move_pane(id, target, stacked, before)
                }
                (Drag::Tab(from), None) => {
                    if let Some(at) = insert {
                        self.reorder_terminal_tab(from, at);
                    }
                }
                (Drag::Pane(id), None) => {
                    if in_bar {
                        self.pane_to_tab(id);
                    }
                }
            }
        } else if !ctx.input(|i| i.pointer.any_down()) {
            self.drag = None;
        }
    }

    /// Puts tab `from` at position `at` of the tab bar (counted before the move).
    fn reorder_terminal_tab(&mut self, from: usize, at: usize) {
        if from >= self.terminals.len() {
            return;
        }
        let to = if at > from { at - 1 } else { at }.min(self.terminals.len() - 1);
        if to == from {
            return;
        }
        let tab = self.terminals.remove(from);
        self.terminals.insert(to, tab);
        // The active tab follows its content.
        self.active_terminal = match self.active_terminal {
            a if a == from => to,
            a if from < a && a <= to => a - 1,
            a if to <= a && a < from => a + 1,
            a => a,
        };
    }

    /// Moves pane `id` of the active tab next to pane `target` of the same tab.
    fn move_pane(&mut self, id: u64, target: u64, stacked: bool, before: bool) {
        let Some(tab) = self.terminals.get_mut(self.active_terminal) else {
            return;
        };
        if id == target || tab.count() < 2 {
            return;
        }
        if let Some(pane) = tab.root.take(&|p: &Pane| p.id == id) {
            tab.root.split_with(
                &|p: &Pane| p.id == target,
                stacked,
                before,
                Node::Leaf(pane),
            );
            tab.active = id;
            if let Some(pane) = tab.pane() {
                pane.term.want_focus = true;
            }
        }
    }

    /// Detaches pane `id` of the active tab into a tab of its own.
    fn pane_to_tab(&mut self, id: u64) {
        let Some(tab) = self.terminals.get_mut(self.active_terminal) else {
            return;
        };
        if tab.count() < 2 {
            return;
        }
        let Some(mut pane) = tab.root.take(&|p: &Pane| p.id == id) else {
            return;
        };
        if let Some(first) = tab.root.leaves().first() {
            tab.active = first.id;
        }
        pane.term.want_focus = true;
        self.terminals.push(TerminalTab {
            active: pane.id,
            root: Node::Leaf(pane),
            title: None,
        });
        self.active_terminal = self.terminals.len() - 1;
    }

    /// Moves the panes of tab `from` next to pane `target` of the active tab.
    fn merge_terminal_tab(&mut self, from: usize, target: u64, stacked: bool, before: bool) {
        if from >= self.terminals.len() || from == self.active_terminal {
            return;
        }
        let moved = self.terminals.remove(from);
        let active = self.active_terminal - usize::from(from < self.active_terminal);
        let tab = &mut self.terminals[active];
        let id = moved.active;
        if tab
            .root
            .split_with(&|p: &Pane| p.id == target, stacked, before, moved.root)
        {
            tab.active = id;
            if let Some(pane) = tab.pane() {
                pane.term.want_focus = true;
            }
        }
        self.active_terminal = active;
    }

    fn right_panel(&mut self, ui: &mut egui::Ui) {
        self.dock_panel(ui, Dock::Right);
    }

    /// The notifications tool window: what the IDE and its plugins said.
    fn notifications_panel(&mut self, ui: &mut egui::Ui) {
        let hide = self.tool_header(ui, "Notifications", |ide, ui| {
            if ui::icon_button(ui, "delete", tr!("clear_all")).clicked() {
                ide.notes.clear();
                ide.balloons.clear();
            }
        });
        if hide {
            self.show_notifications = false;
        }
        let t = self.theme(ui.ctx());
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if self.notes.is_empty() {
                    ui.add_space(30.0);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(tr!("no_notifications")).color(t.text_secondary));
                    });
                }
                for note in self.notes.iter().rev() {
                    egui::Frame::new()
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.add(ui::icon(ui, if note.error { "error" } else { "info" }));
                                ui.label(RichText::new(&note.title).font(ui::semibold(13.0)));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui::icon_button(ui, "copy", tr!("copy_notification"))
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(note.copy_text());
                                        }
                                        ui.label(
                                            RichText::new(ago(note.at))
                                                .small()
                                                .color(t.text_secondary),
                                        );
                                    },
                                );
                            });
                            ui.label(&note.text);
                        });
                    ui.separator();
                }
            });
    }

    fn balloons(&mut self, ctx: &egui::Context) {
        let t = self.theme(ctx);
        self.balloons.retain(|&i| {
            self.notes.get(i).is_some_and(|n| {
                // One that offers something stays long enough to be read.
                let shown = if n.action.is_some() { 20 } else { 6 };
                n.error || n.at.elapsed() < Duration::from_secs(shown)
            })
        });
        if self.balloons.is_empty() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(500));
        let mut close = None;
        let mut open_log = false;
        let mut act = None;
        egui::Area::new(egui::Id::unique("balloons"))
            .anchor(Align2::RIGHT_BOTTOM, vec2(-16.0, -(STATUS_HEIGHT + 12.0)))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                for &index in self.balloons.iter().rev().take(3) {
                    let note = &self.notes[index];
                    egui::Frame::popup(ui.style())
                        .fill(t.popup)
                        .corner_radius(t.components.window.radius)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.set_width(360.0);
                            ui.horizontal(|ui| {
                                ui.add(ui::icon(ui, if note.error { "error" } else { "info" }));
                                ui.label(RichText::new(&note.title).font(ui::semibold(13.0)));
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui::icon_button(ui, "closeSmall", tr!("close")).clicked()
                                        {
                                            close = Some(index);
                                        }
                                        if ui::icon_button(ui, "copy", tr!("copy_notification"))
                                            .clicked()
                                        {
                                            ui.ctx().copy_text(note.copy_text());
                                        }
                                    },
                                );
                            });
                            let text: String = note.text.chars().take(600).collect();
                            ui.label(text);
                            if note.error && ui.link(tr!("show_notifications")).clicked() {
                                open_log = true;
                            }
                            if note.action.is_some() && ui.link(tr!("undo")).clicked() {
                                act = Some(index);
                            }
                        });
                    ui.add_space(8.0);
                }
            });
        if let Some(index) = close {
            self.balloons.retain(|&i| i != index);
        }
        if let Some(index) = act {
            self.balloons.retain(|&i| i != index);
            if let Some(action) = self.notes.get_mut(index).and_then(|n| n.action.take()) {
                self.run_note_action(action, ctx);
            }
        }
        if open_log {
            self.show_tool(&NOTIFICATIONS_TOOL);
            self.balloons.clear();
        }
    }

    // ---- Editor -------------------------------------------------------------------------

    fn editor(&mut self, ui: &mut egui::Ui) {
        self.sync_open_documents();
        let ctx = &ui.ctx().clone();
        let gutter = self.gutter();
        let mut gutter_command = None;
        let mut run_line = None;
        let mut break_line = None;
        let mut describe_line = None;
        let mut reformat = false;
        let mut navigate: Option<(crate::languages::Location, Option<PathBuf>, usize)> = None;
        let mut file_edits: Vec<(PathBuf, Vec<crate::languages::TextEdit>)> = Vec::new();
        let mut new_layout = None;
        let t = self.theme(ctx);
        // The space of the bottom corners stays empty so that the code, painted in a
        // rectangle, does not hide their rounding.
        let response = egui::CentralPanel::default()
            .frame(self.island(ctx).inner_margin(Margin {
                bottom: ui::points(t.components.island.radius).min(127) as i8,
                ..Margin::ZERO
            }))
            .show(ui, |ui| {
                // The other groups, and the place left for the main one.
                let full = ui.available_rect_before_wrap();
                let mut main = self.layout_ui(ui, full, None).unwrap_or(full);
                // Distraction-free: the text in a column in the middle, as wide as the right
                // margin, when the editor is not split.
                if self.distraction_free() && main == full {
                    let font = FontId::monospace(self.editor_font_size());
                    let char_width = ui.fonts_mut(|f| f.glyph_width(&font, 'M'));
                    let width = appearance::COLUMN_CHARS * char_width + 80.0;
                    if width < main.width() {
                        main = Rect::from_center_size(main.center(), vec2(width, main.height()));
                    }
                }
                let ui = &mut ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(main)
                        .layout(egui::Layout::top_down(egui::Align::Min)),
                );
                ui.set_clip_rect(main);
                if self.documents.is_empty() {
                    self.welcome(ui);
                    return;
                }
                let chrome_hidden = self.chrome_hidden();
                if !chrome_hidden {
                    self.tabs(ui);
                }
                // Distraction-free: no line numbers, gutter icons nor annotations.
                let quiet = self.distraction_free();
                let font_size = self.editor_font_size();
                let uncolored = self.uncolored_languages();
                let enabled_builtins: Vec<bool> = self
                    .builtins
                    .iter()
                    .map(|p| self.builtin_enabled(p.id()))
                    .collect();
                let Some(doc) = self.documents.get_mut(self.active) else {
                    return;
                };
                if let Some(loading) = &doc.loading {
                    ui.add(
                        egui::ProgressBar::new(loading.progress())
                            .desired_height(3.0)
                            .corner_radius(0),
                    );
                    return;
                }
                // A diff: the file before and after, in editors of their own.
                if let Some(diff) = &mut doc.diff {
                    let highlight = !uncolored.contains(&diff.language());
                    let font = FontId::monospace(font_size);
                    diff.show(ui, &t, font, highlight);
                    return;
                }
                let mut find_action = self
                    .find_request
                    .take()
                    .unwrap_or(crate::find::Action::None);
                if self.find.open {
                    self.find
                        .refresh(self.active, doc.view.revision(), &doc.text);
                    let selection = doc.view.selection();
                    egui::Frame::new()
                        .fill(t.frame)
                        .inner_margin(Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            let action = self.find.ui(ui, &t, &selection);
                            if action != crate::find::Action::None {
                                find_action = action;
                            }
                        });
                } else if find_action != crate::find::Action::None && !self.find.query.is_empty() {
                    self.find
                        .refresh(self.active, doc.view.revision(), &doc.text);
                }
                // A plugin previewing this document (Markdown): layout switch and preview.
                let preview = doc.path.clone().and_then(|path| {
                    self.builtins
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| enabled_builtins[*i])
                        .find_map(|(i, p)| {
                            p.editor_layout(&path)
                                .map(|layout| (i, path.clone(), layout))
                        })
                });
                if let Some((plugin, path, layout)) = &preview {
                    if self.builtins[*plugin].layout_switch(path) {
                        let visual = self.builtins[*plugin].visual_editing(path);
                        let width = if visual { 4.0 } else { 3.0 } * ui::BUTTON + 6.0;
                        let pos = pos2(
                            ui.max_rect().right() - width - 22.0,
                            ui.cursor().top() + 8.0,
                        );
                        egui::Area::new(egui::Id::unique("editor_layout"))
                            .fixed_pos(pos)
                            .order(egui::Order::Middle)
                            .show(ctx, |ui| {
                                egui::Frame::new()
                                    .fill(t.frame)
                                    .stroke(Stroke::new(1.0_f32, t.border))
                                    .corner_radius(t.components.card.radius)
                                    .inner_margin(2)
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 0.0;
                                            for (choice, icon, tooltip) in [
                                                (
                                                    EditorLayout::Text,
                                                    "editorOnly",
                                                    tr!("editor_only"),
                                                ),
                                                (
                                                    EditorLayout::Split,
                                                    "editorPreview",
                                                    tr!("editor_preview"),
                                                ),
                                                (
                                                    EditorLayout::Preview,
                                                    "previewOnly",
                                                    tr!("preview_only"),
                                                ),
                                                (
                                                    EditorLayout::Visual,
                                                    "edit",
                                                    tr!("visual_editor"),
                                                ),
                                            ] {
                                                if choice == EditorLayout::Visual && !visual {
                                                    continue;
                                                }
                                                if ui::icon_toggle(
                                                    ui,
                                                    icon,
                                                    *layout == choice,
                                                    tooltip,
                                                )
                                                .clicked()
                                                {
                                                    new_layout =
                                                        Some((*plugin, path.clone(), choice));
                                                }
                                            }
                                        });
                                    });
                            });
                    }
                    match layout {
                        EditorLayout::Preview => {
                            let sync = self.scroll_sync.take();
                            self.builtins[*plugin].preview(ui, path, &mut doc.text, sync);
                            return;
                        }
                        EditorLayout::Split => {
                            let sync = self.scroll_sync.take();
                            let half = (ui.available_width() / 2.0).max(200.0);
                            egui::Panel::right(egui::Id::unique(("preview", path)))
                                .resizable(true)
                                .default_size(half)
                                .size_range(200.0..=(ui.available_width() - 200.0).max(220.0))
                                .frame(egui::Frame::NONE)
                                .show(ui, |ui| {
                                    self.builtins[*plugin].preview(ui, path, &mut doc.text, sync);
                                });
                        }
                        EditorLayout::Visual => {
                            self.builtins[*plugin].visual_editor(ui, path, &mut doc.text);
                            return;
                        }
                        EditorLayout::Text => {}
                    }
                }
                let split = preview.as_ref().is_some_and(|p| p.2 == EditorLayout::Split);
                // Ctrl + wheel over the editor zooms the font (egui reports it as a zoom).
                if !self.settings.wheel_zoom_off && ui.rect_contains_pointer(ui.max_rect()) {
                    let zoom = ui.ctx().input(|i| i.zoom_delta());
                    if (zoom - 1.0).abs() > f32::EPSILON {
                        // One point per notch of a wheel; a touchpad accumulates small steps.
                        let id = egui::Id::unique("editor_wheel_zoom");
                        let total = ui.data_mut(|d| {
                            let acc = d.get_temp_mut_or_default::<f32>(id);
                            *acc += zoom.ln();
                            let steps = (*acc / 0.1).trunc();
                            *acc -= steps * 0.1;
                            steps
                        });
                        if self.appearance.mode == appearance::Mode::Presentation {
                            // Until the mode ends: Settings keeps its size.
                            let size = &mut self.appearance.presentation_size;
                            let new = (*size + total).clamp(8.0, 72.0);
                            if new != *size {
                                *size = new;
                                self.zoom_hint = Some(Instant::now());
                            }
                        } else {
                            let size = (self.settings.font_size + total).clamp(8.0, 36.0);
                            if size != self.settings.font_size {
                                self.settings.font_size = size;
                                self.zoom_hint = Some(Instant::now());
                                ui::install(ui.ctx(), self.theme_now, size);
                            }
                        }
                    }
                }
                if let Some(at) = self.zoom_hint {
                    const SHOW_FOR: Duration = Duration::from_millis(1200);
                    if at.elapsed() >= SHOW_FOR {
                        self.zoom_hint = None;
                    } else {
                        let painter = ui.ctx().layer_painter(egui::LayerId::new(
                            egui::Order::Tooltip,
                            egui::Id::unique("zoom_hint"),
                        ));
                        let galley = painter.layout_no_wrap(
                            format!(
                                "{} px",
                                if self.appearance.mode == appearance::Mode::Presentation {
                                    self.appearance.presentation_size
                                } else {
                                    self.settings.font_size
                                }
                            ),
                            ui::semibold(13.0),
                            t.text,
                        );
                        let rect = Rect::from_min_size(
                            pos2(
                                ui.max_rect().right() - galley.size().x - 40.0,
                                ui.max_rect().top() + 14.0,
                            ),
                            galley.size() + vec2(24.0, 14.0),
                        );
                        painter.rect(
                            rect,
                            t.components.card.radius,
                            t.popup,
                            Stroke::new(1.0_f32, t.border),
                            StrokeKind::Inside,
                        );
                        painter.galley(rect.min + vec2(12.0, 7.0), galley, t.text);
                        ui.ctx().request_repaint_after(SHOW_FOR - at.elapsed());
                    }
                }
                // Again: Ctrl + wheel may have changed it just above.
                let font = FontId::monospace(appearance::font_size(
                    &self.appearance,
                    self.settings.font_size,
                ));
                let assist = self.languages.assists(&doc.path, &doc.language).then(|| {
                    crate::editor::Assist {
                        service: &self.languages,
                        doc: crate::languages::DocRef {
                            key: doc_key(&doc.path, self.active),
                            path: doc.path.clone(),
                            language: doc.language.clone(),
                        },
                    }
                });
                let bookmark_lines = Ide::bookmark_lines(
                    &mut self.bookmarks,
                    &mut self.bookmark_rev,
                    self.active,
                    &self.root,
                    &doc.path,
                    &doc.text,
                    doc.view.revision(),
                );
                let options = crate::editor::Options {
                    language: &doc.language,
                    highlight: !uncolored.contains(&doc.language.as_str()),
                    font,
                    theme: t,
                    marks: &[],
                    run_marks: &[],
                    breakpoints: &[],
                    breakable: doc.path.is_some(),
                    execution_line: None,
                    annotations: None,
                    gutter_commands: &[],
                    assist,
                    search: if self.find.open {
                        self.find.matches()
                    } else {
                        &[]
                    },
                    read_only: doc.read_only,
                    inlay_hints: !self.settings.inlay_hints_off,
                    bookmarks: &bookmark_lines,
                    sticky_lines: !self.settings.sticky_lines_off,
                    breadcrumbs: !self.settings.breadcrumbs_off && !chrome_hidden,
                    spellcheck: !self.settings.spellcheck_off,
                    line_colors: &[],
                    coverage: &[],
                    line_numbers: !quiet,
                };
                let options = gutter.apply(options, quiet);
                let editor_id = egui::Id::unique(("source", doc.path.clone(), self.active));
                doc.view.allow_inline_completion(doc.path.as_deref());
                let output = doc.view.show(ui, editor_id, &mut doc.text, &options);
                self.appearance.editor_escape |= doc.view.take_escape();
                self.cursor = (output.line, output.column);
                self.problems = (output.errors, output.warnings);
                if let Some(target) = output.navigate {
                    navigate = Some((target, doc.path.clone(), doc.view.cursor));
                }
                file_edits = output.file_edits;
                if let Some(name) = &output.refactoring {
                    crate::features::local_history::label_before(&self.root, name);
                }
                if let Some(message) = output.message {
                    self.status = message;
                }
                if output.command.is_some() {
                    gutter_command = output.command;
                }
                run_line = output.run;
                break_line = output.breakpoint;
                describe_line = output.describe_bookmark;
                reformat |= output.reformat;
                {
                    use crate::find::Action;
                    let selection = doc.view.selection();
                    match find_action {
                        Action::Next | Action::Previous => {
                            if let Some(found) =
                                self.find.neighbor(&selection, find_action == Action::Next)
                            {
                                doc.view.select(found.start, found.end);
                            }
                        }
                        Action::Replace => {
                            // The selected match is replaced, then the next one is selected.
                            if self.find.position(&selection).is_some()
                                && let Some(re) = self.find.regex().cloned()
                            {
                                let new = crate::search::replace_all(
                                    &doc.text[selection.clone()],
                                    &re,
                                    &self.find.replace,
                                    self.find.options,
                                );
                                doc.view
                                    .replace_range(&mut doc.text, selection.clone(), &new);
                                self.find
                                    .refresh(self.active, doc.view.revision(), &doc.text);
                                let caret = doc.view.selection();
                                if let Some(next) =
                                    self.find.neighbor(&(caret.start..caret.start), true)
                                {
                                    doc.view.select(next.start, next.end);
                                }
                            } else if let Some(found) = self.find.neighbor(&selection, true) {
                                doc.view.select(found.start, found.end);
                            }
                        }
                        Action::ReplaceAll => {
                            if let Some(re) = self.find.regex().cloned() {
                                let new = crate::search::replace_all(
                                    &doc.text,
                                    &re,
                                    &self.find.replace,
                                    self.find.options,
                                );
                                if new != doc.text {
                                    let count = self.find.matches().len();
                                    doc.view.replace_text(&mut doc.text, &new);
                                    self.status = trf!("replacement_s", count = count);
                                }
                            }
                        }
                        Action::Close => self.find.open = false,
                        Action::None => {}
                    }
                }
                if split {
                    let fraction = doc.view.scroll_fraction;
                    if output.scrolled && (fraction - self.editor_scroll).abs() > 0.0005 {
                        self.editor_scroll = fraction;
                        self.scroll_sync = Some(fraction);
                        ctx.request_repaint();
                    }
                }
            });
        self.panel_focus(None, response.response.rect);
        if let Some((plugin, path, layout)) = new_layout {
            self.builtins[plugin].set_editor_layout(&path, layout);
        }
        if let Some(line) = run_line {
            self.click_run_mark(self.active, line);
        }
        if let Some(line) = break_line
            && let Some(path) = self.documents.get(self.active).and_then(|d| d.path.clone())
        {
            self.each_builtin(|plugin, ide| plugin.toggle_breakpoint(&path, line, ide));
        }
        if let Some(line) = describe_line
            && let Some(path) = self.documents.get(self.active).and_then(|d| d.path.clone())
        {
            self.describe_bookmark(&path, line);
        }
        if let Some((plugin, command)) = gutter_command {
            self.run_builtin_command(plugin, command);
        }
        if reformat {
            self.reformat_code();
        }
        if let Some((target, from, offset)) = navigate {
            self.go_to(target, from, offset);
        }
        if !file_edits.is_empty() {
            self.apply_file_edits(file_edits);
        }
        self.apply_server_edits();
    }

    fn tabs(&mut self, ui: &mut egui::Ui) {
        let t = self.theme(ui.ctx());
        let mut close = None;
        let mut select = None;
        let mut action = None;
        let mut tab_rects: Vec<Rect> = Vec::new();
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
        let mut child = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(bar.shrink2(vec2(6.0, 0.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let more = ui::icon_button(ui, "moreVertical", tr!("tab_options"));
            egui::Popup::menu(&more)
                .id(egui::Id::unique("tabs_more"))
                .show(|ui| {
                    ui::menu_begin(ui);
                    if ui::menu_item(ui, Some("closeSmall"), tr!("close_tab"), None, false)
                        .clicked()
                    {
                        close = Some(self.active);
                        ui.close();
                    }
                    if ui::menu_item(ui, None, tr!("close_other_tabs"), None, false).clicked() {
                        // Modified documents stay open, like the active one.
                        let keep = self.active;
                        // The active tab moves left by the number of closed tabs before it.
                        self.active = self.documents[..keep].iter().filter(|d| d.dirty()).count();
                        let mut index = 0;
                        self.documents.retain(|d| {
                            let kept = index == keep || d.dirty();
                            index += 1;
                            kept
                        });
                        ui.close();
                    }
                    if ui::menu_item(ui, None, tr!("close_all"), None, false).clicked() {
                        self.documents.retain(Document::dirty);
                        self.active = 0;
                        ui.close();
                    }
                    ui.separator();
                    if ui::menu_item(ui, None, tr!("split_right"), None, false).clicked() {
                        self.split_to(false);
                        ui.close();
                    }
                    if ui::menu_item(ui, None, tr!("split_down"), None, false).clicked() {
                        self.split_to(true);
                        ui.close();
                    }
                    if self.has_splits()
                        && ui::menu_item(ui, None, tr!("close_split"), None, false).clicked()
                    {
                        self.close_splits();
                        ui.close();
                    }
                });
            let list = ui::icon_button(ui, "chevronDown", tr!("open_tabs"));
            egui::Popup::menu(&list)
                .id(egui::Id::unique("tabs_list"))
                .show(|ui| {
                    ui::menu_begin(ui);
                    for (i, doc) in self.documents.iter().enumerate() {
                        let mark = (i == self.active).then_some("greenCheckmark");
                        if ui::menu_item(ui, mark, &doc.title(), None, false).clicked() {
                            select = Some(i);
                            ui.close();
                        }
                    }
                });
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                egui::ScrollArea::horizontal()
                    .id_salt("tabs")
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        for (i, doc) in self.documents.iter().enumerate() {
                            let active = i == self.active;
                            let title = doc.title();
                            let path = doc.path.clone().unwrap_or_default();
                            let vcs = self
                                .builtins
                                .iter()
                                .filter(|p| self.builtin_enabled(p.id()))
                                .find_map(|p| p.file_color(&path));
                            let color = vcs.unwrap_or(t.text);
                            let galley = ui.painter().layout_no_wrap(
                                title.clone(),
                                FontId::proportional(13.0),
                                color,
                            );
                            let size =
                                vec2(10.0 + 16.0 + 6.0 + galley.size().x + 6.0 + 16.0 + 8.0, 28.0);
                            let (rect, response) =
                                ui.allocate_exact_size(size, Sense::click_and_drag());
                            tab_rects.push(rect);
                            if response.dragged() && ui.input(|i| i.pointer.is_decidedly_dragging())
                            {
                                self.doc_drag = Some(i);
                                self.tab_drag =
                                    Some((groups::TabDrag::Main(i), egui::ViewportId::ROOT));
                            }
                            ui::paint_tab(ui, rect, active, response.hovered());
                            let icon = Rect::from_min_size(
                                pos2(rect.left() + 10.0, rect.center().y - 8.0),
                                vec2(16.0, 16.0),
                            );
                            egui::Image::new(self.file_icon(ui.ctx(), &path)).paint_at(ui, icon);
                            ui.painter().galley(
                                pos2(icon.right() + 6.0, rect.center().y - galley.size().y / 2.0),
                                galley,
                                color,
                            );
                            let close_rect = Rect::from_min_size(
                                pos2(rect.right() - 24.0, rect.center().y - 8.0),
                                vec2(16.0, 16.0),
                            );
                            let close_response = ui.interact(
                                close_rect,
                                egui::Id::unique(("tab_close", i)),
                                Sense::click(),
                            );
                            if doc.dirty() && !response.hovered() && !close_response.hovered() {
                                ui.painter().circle_filled(
                                    close_rect.center(),
                                    3.5,
                                    t.text_secondary,
                                );
                            } else if active || response.hovered() || close_response.hovered() {
                                let icon = if close_response.hovered() {
                                    "closeSmallHovered"
                                } else {
                                    "closeSmall"
                                };
                                ui::paint_icon(ui, icon, close_rect);
                            }
                            if close_response.clicked() || response.middle_clicked() {
                                close = Some(i);
                            } else if response.clicked() {
                                select = Some(i);
                            }
                            let tooltip = doc.path.as_deref().map_or(tr!("untitled").into(), |p| {
                                project::simplify(p).display().to_string()
                            });
                            let has_path = doc.path.is_some();
                            response.context_menu(|ui| {
                                ui::menu_begin(ui);
                                if ui::menu_item(
                                    ui,
                                    Some("closeSmall"),
                                    tr!("close"),
                                    Some(&crate::keymap::shortcut("file.close_tab")),
                                    false,
                                )
                                .clicked()
                                {
                                    close = Some(i);
                                    ui.close();
                                }
                                if ui::menu_item(ui, None, tr!("close_others"), None, false)
                                    .clicked()
                                {
                                    action = Some(TabAction::CloseOthers(i));
                                    ui.close();
                                }
                                if ui::menu_item(ui, None, tr!("close_tabs_right"), None, false)
                                    .clicked()
                                {
                                    action = Some(TabAction::CloseRight(i));
                                    ui.close();
                                }
                                if ui::menu_item(ui, None, tr!("close_all"), None, false).clicked()
                                {
                                    action = Some(TabAction::CloseAll);
                                    ui.close();
                                }
                                if has_path {
                                    ui::menu_separator(ui);
                                    for (icon, label, down) in [
                                        ("sideBySide", tr!("split_right"), false),
                                        ("unified", tr!("split_down"), true),
                                    ] {
                                        if ui::menu_item(ui, Some(icon), label, None, false)
                                            .clicked()
                                        {
                                            action = Some(TabAction::Split(i, down));
                                            ui.close();
                                        }
                                    }
                                    if ui::menu_item(
                                        ui,
                                        Some("openNewTab"),
                                        tr!("open_in_new_window"),
                                        None,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        action = Some(TabAction::Detach(i));
                                        ui.close();
                                    }
                                    ui::menu_separator(ui);
                                    if ui::menu_item(
                                        ui,
                                        Some("copy"),
                                        tr!("copy_path"),
                                        None,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        action = Some(TabAction::CopyPath(i));
                                        ui.close();
                                    }
                                    if ui::menu_item(
                                        ui,
                                        Some("project"),
                                        tr!("show_project"),
                                        None,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        action = Some(TabAction::Reveal(i));
                                        ui.close();
                                    }
                                    if ui::menu_item(
                                        ui,
                                        Some("locate"),
                                        tr!("show_explorer"),
                                        None,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        action = Some(TabAction::Explorer(i));
                                        ui.close();
                                    }
                                }
                            });
                            response.on_hover_text(tooltip);
                        }
                    });
            });
        });
        if let Some(i) = select {
            self.active = i;
        }
        if let Some(i) = close {
            self.request(Pending::Close(i));
        }
        if let Some(action) = action {
            self.tab_action(action);
        }
        self.tab_drag(ui, bar, &tab_rects, &t);
    }

    /// Drag along the tab bar reorders the editor tabs; elsewhere the groups take the drop.
    fn tab_drag(&mut self, ui: &egui::Ui, bar: Rect, rects: &[Rect], t: &Theme) {
        self.main_bar = Some(bar);
        let Some(from) = self.doc_drag else { return };
        let ctx = ui.ctx();
        let pointer = ctx.pointer_interact_pos().filter(|p| bar.contains(*p));
        let at = pointer.map(|p| rects.iter().filter(|r| r.center().x < p.x).count());
        if let Some(at) = at {
            let x = match rects.get(at) {
                Some(r) => r.left() - 1.0,
                None => rects.last().map_or(bar.left(), |r| r.right() + 1.0),
            };
            ui.painter().rect_filled(
                Rect::from_min_size(pos2(x, bar.center().y - 14.0), vec2(2.0, 28.0)),
                1.0,
                t.accent,
            );
        }
        if ctx.input(|i| i.pointer.any_released()) {
            self.doc_drag = None;
            if let Some(at) = at
                && from < self.documents.len()
            {
                let to = if at > from { at - 1 } else { at }.min(self.documents.len() - 1);
                if to != from {
                    let doc = self.documents.remove(from);
                    self.documents.insert(to, doc);
                    // The active tab follows its content.
                    self.active = match self.active {
                        a if a == from => to,
                        a if from < a && a <= to => a - 1,
                        a if to <= a && a < from => a + 1,
                        a => a,
                    };
                }
            }
        } else if !ctx.input(|i| i.pointer.any_down()) {
            self.doc_drag = None;
        }
    }

    /// Closes the documents `keep` rejects; modified ones always stay.
    fn retain_documents(&mut self, keep: impl Fn(usize) -> bool) {
        let (mut index, mut kept, mut active) = (0, 0, None);
        let current = self.active;
        self.documents.retain(|d| {
            let stay = d.dirty() || keep(index);
            if stay {
                if index == current {
                    active = Some(kept);
                }
                kept += 1;
            }
            index += 1;
            stay
        });
        self.active = active.unwrap_or(current.min(self.documents.len().saturating_sub(1)));
    }

    fn tab_action(&mut self, action: TabAction) {
        let path_of = |ide: &Ide, i: usize| ide.documents.get(i).and_then(|d| d.path.clone());
        match action {
            TabAction::Split(i, down) => self.split_doc(i, down),
            TabAction::Detach(i) => self.detach(i, None),
            TabAction::CloseOthers(i) => {
                self.active = i.min(self.documents.len().saturating_sub(1));
                self.retain_documents(|n| n == i);
            }
            TabAction::CloseRight(i) => self.retain_documents(|n| n <= i),
            TabAction::CloseAll => self.retain_documents(|_| false),
            TabAction::CopyPath(i) => {
                if let Some(path) = path_of(self, i) {
                    self.pending_copy = Some(project::simplify(&path).display().to_string());
                }
            }
            TabAction::Reveal(i) => {
                if let Some(path) = path_of(self, i) {
                    self.reveal(&path);
                }
            }
            TabAction::Explorer(i) => {
                if let Some(path) = path_of(self, i) {
                    let target = project::simplify(&path);
                    #[cfg(windows)]
                    let _ = std::process::Command::new("explorer")
                        .arg(format!("/select,{}", target.display()))
                        .spawn();
                    #[cfg(not(windows))]
                    let _ = std::process::Command::new("xdg-open")
                        .arg(target.parent().unwrap_or(&target))
                        .spawn();
                }
            }
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        let t = self.theme(ui.ctx());
        let rect = ui.max_rect();
        let keys = crate::keymap::shortcut;
        let lines = [
            (tr!("search_everywhere"), tr!("double_shift").to_string()),
            (tr!("go_file"), keys("navigate.file")),
            (tr!("recent_files"), keys("navigate.recent_files")),
            (tr!("go_symbol"), keys("navigate.symbol")),
            (tr!("new_file"), keys("file.new")),
            ("Terminal", keys("window.terminal")),
            ("Commit", keys("git.commit")),
        ];
        let top = rect.center().y - lines.len() as f32 * 15.0 - 20.0;
        for (i, (label, shortcut)) in lines.iter().enumerate() {
            let y = top + i as f32 * 30.0;
            ui.painter().text(
                pos2(rect.center().x - 6.0, y),
                Align2::RIGHT_CENTER,
                *label,
                FontId::proportional(13.5),
                t.text_secondary,
            );
            ui.painter().text(
                pos2(rect.center().x + 6.0, y),
                Align2::LEFT_CENTER,
                shortcut,
                FontId::proportional(13.5),
                t.link,
            );
        }
        ui.painter().text(
            pos2(rect.center().x, top + lines.len() as f32 * 30.0 + 16.0),
            Align2::CENTER_CENTER,
            tr!("drop_files_here_open_them"),
            FontId::proportional(13.5),
            t.text_secondary,
        );
    }

    // ---- Status bar ---------------------------------------------------------------------

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        if self.chrome_hidden() {
            return;
        }
        let ctx = &ui.ctx().clone();
        let t = self.theme(ctx);
        let mut open_problems = false;
        // Chosen in the menus of the encoding and of the line endings.
        let mut encoding_change: Option<(crate::encoding::TextEncoding, bool)> = None;
        let mut ending_change: Option<crate::encoding::LineEnding> = None;
        egui::Panel::bottom("status")
            .exact_size(STATUS_HEIGHT)
            .frame(egui::Frame::new().inner_margin(Margin::symmetric(8, 0)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui::over_backdrop(ui);
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    // A project in a WSL distribution: WSL before its path.
                    if let Some(wsl) = crate::wsl::parse(&self.root) {
                        // Not a button: nothing lights up under the pointer.
                        ui::status_text_fixed(ui, "WSL", "WSL")
                            .on_hover_text(trf!("wsl_distribution", distro = wsl.distro));
                        ui.add_space(4.0);
                    }
                    // Breadcrumbs: project, folders, file.
                    let mut crumbs = vec![(
                        self.root
                            .file_name()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned(),
                        self.root.clone(),
                    )];
                    if let Some(path) = self.documents.get(self.active).and_then(|d| d.path.clone())
                    {
                        if let Ok(relative) = path.strip_prefix(&self.root) {
                            let mut current = self.root.clone();
                            for part in relative.components() {
                                current.push(part);
                                crumbs.push((
                                    part.as_os_str().to_string_lossy().into_owned(),
                                    current.clone(),
                                ));
                            }
                        } else {
                            // A file outside the project: its own path from the drive (`C:`),
                            // without the `\\?\` of canonical Windows paths nor a `\` crumb.
                            crumbs.clear();
                            let mut current = PathBuf::new();
                            for part in project::simplify(&path).components() {
                                current.push(part);
                                if part == std::path::Component::RootDir {
                                    continue;
                                }
                                crumbs.push((
                                    part.as_os_str().to_string_lossy().into_owned(),
                                    current.clone(),
                                ));
                            }
                        }
                    }
                    let last = crumbs.len() - 1;
                    for (i, (name, path)) in crumbs.into_iter().enumerate() {
                        if i > 0 {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(14.0, 16.0), Sense::hover());
                            egui::Image::new(ui::icon_source("chevronRight", t.dark))
                                .tint(Color32::from_white_alpha(150))
                                .paint_at(ui, rect.expand(1.0));
                        }
                        if ui::status_text(ui, &name).clicked() && i < last {
                            self.show_tool(&PROJECT_TOOL);
                            self.tree_select_only(&path);
                            let mut dir = Some(path.as_path());
                            while let Some(d) = dir.filter(|d| d.starts_with(&self.root)) {
                                self.expanded.insert(d.to_path_buf());
                                dir = d.parent();
                            }
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        // Memory and processor use of the IDE, in the corner.
                        if let Some(summary) = crate::stats::summary() {
                            ui::status_text_fixed(ui, &summary, tr!("ram_9999_mb_cpu_99"))
                                .on_hover_text(trf!(
                                    "memory_ram_processor_used_by",
                                    memory_bytes =
                                        crate::stats::format_memory(crate::stats::memory_bytes()),
                                    cpu_percent = format!("{:.1}", crate::stats::cpu_percent())
                                ));
                            ui.add_space(8.0);
                            ctx.request_repaint_after(Duration::from_secs(1));
                        }
                        // Background tasks, next to it, as IntelliJ shows them.
                        let running = crate::tasks::running();
                        if let Some(first) = running.first() {
                            let more = if running.len() > 1 {
                                format!(" (+{})", running.len() - 1)
                            } else {
                                String::new()
                            };
                            let text = ui
                                .label(
                                    RichText::new(format!("{}{more}…", first.title))
                                        .size(12.5)
                                        .color(t.text_secondary),
                                )
                                .on_hover_ui(|ui| {
                                    for task in &running {
                                        ui.label(format!(
                                            "{} · {} s",
                                            task.title,
                                            task.elapsed.as_secs()
                                        ));
                                    }
                                });
                            let _ = text;
                            ui.add(egui::Spinner::new().size(12.0).color(t.text_secondary));
                            ui.add_space(10.0);
                            ctx.request_repaint_after(Duration::from_millis(250));
                        }
                        if self.graph.enabled() {
                            let state = self.graph.status();
                            let text = if state.updated == 0 {
                                tr!("context_graph_being_prepared").to_string()
                            } else {
                                trf!(
                                    "context_graph_files_symbols_groups",
                                    files = state.files,
                                    symbols = state.symbols,
                                    groups = state.groups
                                )
                            };
                            ui::status_text(ui, tr!("graph")).on_hover_text(text);
                        }
                        // The eye: what an ignore file ignores is shown, dimmed, or left out.
                        let hidden = self.settings.hide_ignored;
                        if ui::icon_toggle(
                            ui,
                            if hidden { "hide" } else { "show" },
                            hidden,
                            if hidden {
                                tr!("show_ignored_files")
                            } else {
                                tr!("hide_ignored_files")
                            },
                        )
                        .clicked()
                        {
                            self.settings.hide_ignored = !hidden;
                            let _ = self.persist_settings();
                        }
                        self.each_builtin(|plugin, ide| plugin.status_bar(ui, ide));
                        crate::features::ai::inline::status_bar(ui);
                        if let Some(doc) = self.documents.get(self.active) {
                            // Sampled, on every frame: the first 2000 lines within the first
                            // 64 KB, borrowed. A minified file is one line of megabytes; copying
                            // it each frame made scrolling stutter.
                            let mut end = doc.text.len().min(64 * 1024);
                            while !doc.text.is_char_boundary(end) {
                                end -= 1;
                            }
                            let head = &doc.text[..end];
                            let end = head
                                .match_indices('\n')
                                .nth(1999)
                                .map_or(head.len(), |(i, _)| i);
                            let sample = &head[..end];
                            let indent = if sample.contains("\n\t") {
                                tr!("tab").to_string()
                            } else {
                                let width = sample
                                    .lines()
                                    .filter_map(|l| {
                                        let n = l.len() - l.trim_start_matches(' ').len();
                                        (n > 0 && !l.trim().is_empty()).then_some(n)
                                    })
                                    .min()
                                    .unwrap_or(4);
                                trf!("spaces", width = width)
                            };
                            ui::status_text(ui, &indent);
                            let encoding = ui::status_text(ui, &doc.encoding.label())
                                .on_hover_text(tr!("encoding_tooltip"));
                            let ending = crate::encoding::LineEnding::of(&doc.text);
                            let endings = ui::status_text(ui, ending.label())
                                .on_hover_text(tr!("line_endings_tooltip"));
                            let current = doc.encoding;
                            egui::Popup::menu(&encoding)
                                .id(egui::Id::unique("status_encoding"))
                                .show(|ui| {
                                    ui::menu_begin(ui);
                                    for (title, reopen) in [
                                        (tr!("encoding_reopen"), true),
                                        (tr!("encoding_convert"), false),
                                    ] {
                                        ui::menu_title(ui, title);
                                        for choice in crate::encoding::ALL {
                                            let icon =
                                                (choice == current).then_some("greenCheckmark");
                                            if ui::menu_item(ui, icon, &choice.label(), None, false)
                                                .clicked()
                                            {
                                                encoding_change = Some((choice, reopen));
                                                ui.close();
                                            }
                                        }
                                    }
                                });
                            egui::Popup::menu(&endings)
                                .id(egui::Id::unique("status_line_endings"))
                                .show(|ui| {
                                    ui::menu_begin(ui);
                                    ui::menu_title(ui, tr!("line_endings"));
                                    for choice in crate::encoding::LineEnding::ALL {
                                        let icon = (choice == ending).then_some("greenCheckmark");
                                        if ui::menu_item(ui, icon, choice.label(), None, false)
                                            .clicked()
                                        {
                                            ending_change = Some(choice);
                                            ui.close();
                                        }
                                    }
                                });
                            ui::status_text(ui, &format!("{}:{}", self.cursor.0, self.cursor.1));
                            let (errors, warnings) = self.problems;
                            if errors + warnings > 0 {
                                let mut parts = Vec::new();
                                if errors > 0 {
                                    parts.push(trf!(
                                        "errors_count",
                                        errors = errors,
                                        plural = if errors > 1 { "s" } else { "" }
                                    ));
                                }
                                if warnings > 0 {
                                    parts.push(trf!(
                                        "warning",
                                        warnings = warnings,
                                        plural = if warnings > 1 { "s" } else { "" }
                                    ));
                                }
                                ui.add_space(10.0);
                                let label = ui
                                    .add(
                                        egui::Label::new(
                                            RichText::new(parts.join(", ")).size(12.5).color(
                                                if errors > 0 {
                                                    Color32::from_rgb(0xF0, 0x56, 0x56)
                                                } else {
                                                    Color32::from_rgb(0xE6, 0xB5, 0x4A)
                                                },
                                            ),
                                        )
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_text(tr!("show_problems_alt_6"))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if label.clicked() {
                                    open_problems = true;
                                }
                            }
                            let engine = self.languages.status(&doc.language);
                            if !engine.is_empty() {
                                ui::status_text(ui, &engine);
                            }
                        }
                    });
                });
            });
        if open_problems {
            self.open_tool(&crate::features::problems::TOOL_WINDOWS[0]);
        }
        if let Some(doc) = self.documents.get_mut(self.active) {
            if let Some(ending) = ending_change {
                // Through the editor: one step of undo.
                let new = ending.apply(&doc.text);
                if new != doc.text {
                    doc.view.replace_text(&mut doc.text, &new);
                }
            }
            if let Some((encoding, reopen)) = encoding_change {
                let done = if reopen {
                    doc.reopen_with(encoding)
                } else {
                    doc.convert_to(encoding)
                };
                if let Err(e) = done {
                    let title = tr!("encoding_tooltip").to_string();
                    builtin::Host::balloon(self, &title, e.to_string(), true);
                }
            }
        }
    }

    // ---- Dialogs and popups -------------------------------------------------------------

    fn dialogs(&mut self, ctx: &egui::Context) {
        self.settings_dialog(ctx);
        self.projects_dialog(ctx);
        self.new_project_dialog(ctx);
        self.reformat_dialog(ctx);
        self.project_structure_dialog(ctx);
        self.run_dialog(ctx);
        self.tree_dialogs(ctx);
        self.bookmark_dialog(ctx);
        if self.show_new_file {
            let modal = crate::ui::modal(ctx, "new_file").show(ctx, |ui| {
                ui.set_width(420.0);
                ui::dialog_title(ui, tr!("new_file"));
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.new_name)
                        .hint_text("src/main.rs")
                        .desired_width(f32::INFINITY),
                );
                field.request_focus();
                ui.label(
                    RichText::new(tr!("path_relative_project_missing_folders"))
                        .small()
                        .color(self.theme(ui.ctx()).text_secondary),
                );
                ui::dialog_buttons(ui, tr!("create"))
            });
            let (ok, cancel) = modal.inner;
            if ok {
                let result = (|| -> anyhow::Result<PathBuf> {
                    let path = project::new_file_path(&self.root, &self.new_name)?;
                    if let Some(parent) = path.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&path)?;
                    Ok(path)
                })();
                match result {
                    Ok(path) => {
                        self.open_file(path);
                        self.tree.clear();
                        self.show_new_file = false;
                        self.new_name.clear();
                    }
                    Err(e) => self.status = trf!("error_detail", e = format!("{:#}", e)),
                }
            } else if cancel || modal.should_close() {
                self.show_new_file = false;
            }
        }
        self.palette(ctx);
        self.comparison_window(ctx);
        self.switcher(ctx);
        self.each_builtin(|plugin, ide| plugin.windows(ctx, ide));
        if let Some((pane, agent)) = self.mcp_offer {
            let modal = crate::ui::modal(ctx, "mcp_offer").show(ctx, |ui| {
                ui.set_width(500.0);
                ui::dialog_title(ui, &trf!("connect_atelier", agent = agent.name()));
                ui.label(trf!("atelier_can_give_access_tools", agent = agent.name()));
                ui.add_space(6.0);
                ui.label(
                    RichText::new(match agent {
                        crate::plugins::builtins::mcp::agents::Agent::Codex => {
                            tr!("connection_written_codex_config_toml")
                        }
                        _ => tr!("connection_written_configuration_files_project"),
                    })
                    .small()
                    .color(self.theme(ui.ctx()).text_secondary),
                );
                ui.add_space(12.0);
                let mut choice = None;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::primary_button(ui, tr!("connect")).clicked() {
                        choice = Some(1);
                    }
                    if ui::button(ui, tr!("not_now")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        choice = Some(0);
                    }
                    if ui::button(ui, tr!("connect_every_project"))
                        .on_hover_text(tr!("connect_every_project_hint"))
                        .clicked()
                    {
                        choice = Some(3);
                    }
                    if ui::button(ui, tr!("don_t_ask_again")).clicked() {
                        choice = Some(2);
                    }
                });
                choice
            });
            let key = format!("{}|{}", self.root.display(), agent.id());
            let choice = modal.inner.or_else(|| modal.should_close().then_some(0));
            if let Some(choice) = choice {
                self.mcp_offer = None;
                match choice {
                    1 => {
                        self.settings.mcp_choices.insert(key, true);
                        self.connect_mcp(agent);
                    }
                    2 => {
                        self.settings.mcp_choices.insert(key, false);
                    }
                    3 => self.connect_mcp_everywhere(agent),
                    _ => {}
                }
                self.release_enter(pane);
            }
        }
        if let Some(path) = self.project_choice.clone() {
            let modal = crate::ui::modal(ctx, "project_choice").show(ctx, |ui| {
                ui.set_width(460.0);
                ui::dialog_title(ui, tr!("open_project"));
                ui.label(trf!(
                    "open_window_new_window",
                    path = path.file_name().unwrap_or_default().to_string_lossy()
                ));
                ui.add_space(12.0);
                let mut choice = None;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::button(ui, tr!("cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        choice = Some(0);
                    }
                    if ui::button(ui, tr!("this_window")).clicked() {
                        choice = Some(1);
                    }
                    if ui::primary_button(ui, tr!("new_window")).clicked() {
                        choice = Some(2);
                    }
                });
                choice
            });
            match modal.inner {
                Some(1) => {
                    self.project_choice = None;
                    self.request(Pending::Project(path));
                }
                Some(2) => {
                    self.project_choice = None;
                    self.open_window(path);
                }
                Some(_) => self.project_choice = None,
                None if modal.should_close() => self.project_choice = None,
                None => {}
            }
        }
        if let Some((what, programs)) = self.terminal_close.clone() {
            let modal = crate::ui::modal(ctx, "programs_running").show(ctx, |ui| {
                ui.set_width(460.0);
                ui::dialog_title(ui, tr!("programs_running"));
                ui.label(if what == TerminalClose::Quit {
                    tr!("programs_running_quit")
                } else {
                    tr!("programs_running_detail")
                });
                ui.add_space(4.0);
                for program in &programs {
                    ui.label(RichText::new(program).monospace());
                }
                ui.add_space(12.0);
                let mut close = None;
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::button(ui, tr!("cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        close = Some(false);
                    }
                    let label = if what == TerminalClose::Quit {
                        tr!("exit")
                    } else {
                        tr!("close_anyway")
                    };
                    if ui::primary_button(ui, label).clicked() {
                        close = Some(true);
                    }
                });
                close
            });
            match modal.inner {
                Some(true) => {
                    self.terminal_close = None;
                    self.close_terminals_now(what);
                }
                Some(false) => self.terminal_close = None,
                None if modal.should_close() => self.terminal_close = None,
                None => {}
            }
        }
        if let Some(action) = self.pending.clone() {
            crate::ui::modal(ctx, "unsaved").show(ctx, |ui| {
                ui.set_width(460.0);
                ui::dialog_title(ui, tr!("unsaved_changes"));
                ui.label(tr!("save_modified_files_before_continuing"));
                ui.add_space(4.0);
                for (i, doc) in self.documents.iter().enumerate() {
                    if doc.dirty() && (!matches!(action, Pending::Close(index) if index != i)) {
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::Image::new(self.file_icon(
                                    ui.ctx(),
                                    doc.path.as_deref().unwrap_or(Path::new("")),
                                ))
                                .fit_to_exact_size(vec2(16.0, 16.0)),
                            );
                            ui.label(doc.title());
                        });
                    }
                }
                ui.add_space(12.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::button(ui, tr!("cancel")).clicked()
                        || ui.input(|i| i.key_pressed(egui::Key::Escape))
                    {
                        self.pending = None;
                        // A later quit asks about the terminals again.
                        self.quit_checked = false;
                    }
                    if ui::button(ui, tr!("don_t_save")).clicked() {
                        self.pending = None;
                        self.perform(action.clone());
                    }
                    if ui::primary_button(ui, tr!("save")).clicked() {
                        let saved = match action {
                            Pending::Close(i) => self.save_document(i, false),
                            _ => self.save_all(),
                        };
                        if saved {
                            self.pending = None;
                            self.perform(action.clone());
                        }
                    }
                });
            });
        }
    }

    fn plugin_key(&self, id: &str) -> String {
        format!("{}::{id}", self.root.display())
    }

    /// Go to Symbol: the definitions of the project matching what is typed.
    fn symbol_hits(&mut self) -> Vec<Hit> {
        self.symbol_index.poll();
        let root = self.root.clone();
        let repaint = self.repaint.clone();
        let listed = root.clone();
        self.symbol_index
            .refresh(&root, move || file_index::list(&listed), move || repaint());
        let query = self.palette_query.trim().to_string();
        if query.is_empty() {
            return Vec::new();
        }
        let key = PaletteKey {
            mode: PaletteMode::Symbols,
            query: query.clone(),
            version: (
                Arc::as_ptr(&self.symbol_index.symbols) as usize,
                self.symbol_index.symbols.len() as u64,
            ),
        };
        if let Some((kept, hits)) = &self.palette_cache
            && *kept == key
        {
            return hits.clone();
        }
        let hits: Vec<Hit> = symbols::search(&self.symbol_index.symbols, &query)
            .into_iter()
            .map(|symbol| {
                let relative = symbol
                    .path
                    .strip_prefix(&self.root)
                    .unwrap_or(&symbol.path)
                    .to_string_lossy()
                    .replace('\\', "/");
                Hit {
                    mark: None,
                    label: symbol.name.clone(),
                    hint: format!("{} · {relative}:{}", symbol.kind, symbol.line + 1),
                    icon: None,
                    file: Some(symbol.path.clone()),
                    target: Target::Place(symbol.path.clone(), symbol.line),
                }
            })
            .collect();
        self.palette_cache = Some((key, hits.clone()));
        hits
    }

    /// Ctrl+F2: stops what runs in the active terminal, as Ctrl+C there would.
    fn stop_run(&mut self) {
        // The run of a configuration, else what runs in the active terminal.
        if self.stop_config_run() {
            return;
        }
        let pane = self
            .terminals
            .get_mut(self.active_terminal)
            .and_then(|tab| tab.pane())
            .filter(|pane| !pane.term.exited);
        match pane {
            Some(pane) => {
                let result = pane.term.write(b"\x03");
                self.report(result);
            }
            None => self.status = tr!("nothing_running").into(),
        }
    }

    /// The files used, most recent first: the open ones and the ones closed since.
    fn recent_hits(&self, query: &str) -> Vec<Hit> {
        self.recent_files
            .iter()
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().to_lowercase().contains(query))
            })
            .map(|path| Hit {
                mark: None,
                label: path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
                hint: path
                    .parent()
                    .map(|p| {
                        p.strip_prefix(&self.root)
                            .unwrap_or(p)
                            .to_string_lossy()
                            .replace('\\', "/")
                    })
                    .unwrap_or_default(),
                icon: None,
                file: Some(path.clone()),
                target: Target::File(path.clone()),
            })
            .collect()
    }

    /// The window is named after the project and the open file, as IntelliJ names it: that is
    /// what the taskbar and the window switcher show.
    fn update_window_title(&mut self, ctx: &egui::Context) {
        let project = self
            .root
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let title = match self.documents.get(self.active) {
            Some(doc) if !project.is_empty() => format!("{project} – {}", doc.title()),
            _ if !project.is_empty() => project,
            _ => "Atelier IDE".to_string(),
        };
        if title != self.window_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.window_title = title;
        }
    }

    /// Keeps `recent_files` in the order the files were last in front.
    fn track_recent_files(&mut self) {
        let Some(path) = self.documents.get(self.active).and_then(|d| d.path.clone()) else {
            return;
        };
        if self.recent_files.first() != Some(&path) {
            self.recent_files.retain(|p| p != &path);
            self.recent_files.insert(0, path);
            self.recent_files.truncate(50);
        }
    }

    /// The files whose name holds `query` (in lower case), the closest names first. The search is
    /// kept until the query or the list of files changes.
    fn file_hits(&mut self, query: &str) -> Vec<Hit> {
        let key = PaletteKey {
            mode: PaletteMode::Everywhere,
            query: query.to_string(),
            version: (0, self.file_index.generation),
        };
        if let Some((kept, hits)) = &self.palette_cache
            && *kept == key
        {
            return hits.clone();
        }
        // The name holds the query (at its start first), else its path does, else the letters of
        // the query are in the name in this order (`apprs` finds `app.rs`). A query with a `/`
        // is a path.
        let query = query.trim().replace('\\', "/");
        let by_path = query.contains('/');
        let mut matches: Vec<_> = self
            .file_index
            .entries()
            .iter()
            .filter_map(|e| {
                let tier = if by_path {
                    e.rel.contains(&query).then_some(1)?
                } else if e.name.starts_with(&query) {
                    0
                } else if e.name.contains(&query) {
                    1
                } else if e.rel.contains(&query) {
                    2
                } else if in_order(&query, &e.name) {
                    3
                } else {
                    return None;
                };
                Some((tier, e))
            })
            .collect();
        // In the order of their paths for the rest, whatever order the disk listed them in.
        matches.sort_by(|(a_tier, a), (b_tier, b)| {
            (*a_tier, a.name.len(), a.rel.len())
                .cmp(&(*b_tier, b.name.len(), b.rel.len()))
                .then_with(|| a.rel.cmp(&b.rel))
        });
        let matches = matches.into_iter().map(|(_, e)| e);
        let hits: Vec<Hit> = matches
            .into_iter()
            .take(60)
            .map(|entry| {
                let path = &entry.path;
                let relative = path
                    .parent()
                    .and_then(|p| p.strip_prefix(&self.root).ok())
                    .map(|p| p.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_default();
                Hit {
                    mark: None,
                    label: path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned(),
                    hint: relative,
                    icon: None,
                    file: Some(path.clone()),
                    target: Target::File(path.clone()),
                }
            })
            .collect();
        self.palette_cache = Some((key, hits.clone()));
        hits
    }

    fn palette_hits(&mut self) -> Vec<Hit> {
        let query = self.palette_query.to_lowercase();
        match self.palette_mode {
            PaletteMode::Recent => return self.recent_hits(&query),
            PaletteMode::Line => return line_hit(&query).into_iter().collect(),
            PaletteMode::Symbols => return self.symbol_hits(),
            PaletteMode::Locations => return self.location_hits(),
            PaletteMode::Bookmarks => return self.bookmark_hits(&query),
            PaletteMode::History => return self.history_hits(),
            PaletteMode::Text => return self.text_hits(1, FIND_MAX_HITS),
            PaletteMode::Everywhere | PaletteMode::Actions => {}
        }
        let everywhere = self.palette_mode == PaletteMode::Everywhere;
        let mut hits = Vec::new();
        let typed = self.palette_query.trim();
        for plugin in self
            .builtins
            .iter()
            .filter(|_| everywhere && !typed.is_empty())
        {
            if !self.builtin_enabled(plugin.id()) {
                continue;
            }
            for command in plugin.query_commands(typed) {
                hits.push(Hit {
                    mark: None,
                    label: command.label,
                    hint: String::new(),
                    icon: Some(plugin.icon()),
                    file: None,
                    target: Target::Query(plugin.id(), command.id, typed.to_string()),
                });
            }
        }
        for (i, doc) in self.documents.iter().enumerate().filter(|_| everywhere) {
            if doc.title().to_lowercase().contains(&query) {
                hits.push(Hit {
                    mark: None,
                    label: doc.title(),
                    hint: tr!("open_tab").into(),
                    icon: None,
                    file: Some(doc.path.clone().unwrap_or_default()),
                    target: Target::Tab(i),
                });
            }
        }
        for (i, (label, shortcut, icon)) in ACTIONS.iter().enumerate() {
            if label.get().to_lowercase().contains(&query) {
                hits.push(Hit {
                    mark: None,
                    label: label.get().to_string(),
                    hint: crate::keymap::shortcut(shortcut),
                    icon: Some(*icon),
                    file: None,
                    target: Target::Action(i),
                });
            }
        }
        for (toggle, id, label, ..) in appearance::ACTIONS {
            if label.get().to_lowercase().contains(&query) {
                hits.push(Hit {
                    mark: None,
                    label: label.get().to_string(),
                    hint: crate::keymap::shortcut(id),
                    icon: Some("editorOnly"),
                    file: None,
                    target: Target::Appearance(toggle),
                });
            }
        }
        if self.builtin_enabled(DEBUGGER) {
            for (label, shortcut, command) in DEBUG_ACTIONS {
                if label.get().to_lowercase().contains(&query) {
                    hits.push(Hit {
                        mark: None,
                        label: label.get().to_string(),
                        hint: crate::keymap::shortcut(shortcut),
                        icon: Some("debug"),
                        file: None,
                        target: Target::Builtin(DEBUGGER, command),
                    });
                }
            }
        }
        for plugin in &self.builtins {
            if !self.builtin_enabled(plugin.id()) || !plugin.applies() {
                continue;
            }
            for command in plugin.commands() {
                if debug_action(plugin.id(), command.id) {
                    continue;
                }
                if command.label.to_lowercase().contains(&query) {
                    let (label, hint) = crate::keymap::command_label(plugin.id(), &command);
                    hits.push(Hit {
                        mark: None,
                        label,
                        hint,
                        // The icon of the plugin the command belongs to.
                        icon: Some(plugin.icon()),
                        file: None,
                        target: Target::Builtin(plugin.id(), command.id),
                    });
                }
            }
        }
        if everywhere && !query.is_empty() {
            let repaint = self.repaint.clone();
            self.file_index.poll();
            self.file_index.refresh(&self.root, move || repaint());
            hits.extend(self.file_hits(&query));
            hits.extend(self.text_hits(TEXT_MIN_QUERY, TEXT_MAX_HITS));
        }
        hits
    }

    /// The matches of the text typed in the files of the project, as they arrive. The search
    /// starts again when the text changes.
    fn text_hits(&mut self, shortest: usize, limit: usize) -> Vec<Hit> {
        let query = self.palette_query.trim().to_string();
        if query.chars().count() < shortest {
            self.stop_text_search();
            return Vec::new();
        }
        if self
            .palette_text
            .as_ref()
            .is_none_or(|s| s.query != query || s.limit != limit)
        {
            self.stop_text_search();
            let Ok(re) = crate::search::build(&query, crate::search::Options::default()) else {
                return Vec::new();
            };
            let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let (tx, rx) = std::sync::mpsc::channel();
            let (root, stop, finished, repaint) = (
                self.root.clone(),
                cancel.clone(),
                done.clone(),
                self.repaint.clone(),
            );
            std::thread::spawn(move || {
                crate::search::search_project(&root, &re, "", &stop, limit, |hits| {
                    let _ = tx.send(hits);
                    repaint();
                });
                finished.store(true, std::sync::atomic::Ordering::Relaxed);
                repaint();
            });
            self.palette_text = Some(PaletteText {
                query,
                limit,
                cancel,
                done,
                rx,
                hits: Vec::new(),
            });
        }
        let root = self.root.clone();
        let Some(search) = &mut self.palette_text else {
            return Vec::new();
        };
        while let Ok(found) = search.rx.try_recv() {
            let relative = found
                .path
                .strip_prefix(&root)
                .unwrap_or(&found.path)
                .to_string_lossy()
                .replace('\\', "/");
            for hit in found.hits {
                search.hits.push(Hit {
                    mark: Some((hit.shown_column, hit.shown_column + hit.length)),
                    label: hit.text.clone(),
                    hint: format!("{relative}:{}", hit.line + 1),
                    icon: None,
                    file: Some(found.path.clone()),
                    target: Target::Text(found.path.clone(), hit.line, hit.column, hit.length),
                });
            }
        }
        search.hits.clone()
    }

    fn stop_text_search(&mut self) {
        if let Some(search) = self.palette_text.take() {
            search
                .cancel
                .store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Search Everywhere: a popup under the title bar, driven by the keyboard.
    fn palette(&mut self, ctx: &egui::Context) {
        if !self.show_palette {
            return;
        }
        let t = self.theme(ctx);
        let hits = self.palette_hits();
        let text_mode = self.palette_mode == PaletteMode::Text;
        // Find in Files: Ctrl+Enter shows all the matches in the Find window, to replace them.
        let all = text_mode
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter));
        let searched = self
            .palette_text
            .as_ref()
            .map(|s| s.done.load(std::sync::atomic::Ordering::Relaxed));
        let (down, up, enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
                i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if down {
            self.palette_index = (self.palette_index + 1).min(hits.len().saturating_sub(1));
        }
        if up {
            self.palette_index = self.palette_index.saturating_sub(1);
        }
        self.palette_index = self.palette_index.min(hits.len().saturating_sub(1));
        let mut chosen = enter
            .then(|| hits.get(self.palette_index).map(|h| h.target.clone()))
            .flatten();
        // Shift+F11: F2 edits the description of the selected bookmark.
        if self.palette_mode == PaletteMode::Bookmarks
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::F2))
            && let Some(Target::Place(path, line)) =
                hits.get(self.palette_index).map(|h| h.target.clone())
        {
            self.show_palette = false;
            self.describe_bookmark(&path, line);
            return;
        }
        let width = 680.0_f32.min(ctx.content_rect().width() - 40.0);
        let area = egui::Area::new(egui::Id::unique("search_everywhere"))
            .anchor(Align2::CENTER_TOP, vec2(0.0, 90.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(t.popup)
                    .corner_radius(t.components.window.radius)
                    .inner_margin(Margin::same(0))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(14, 10))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let (title, subtitle) = match self.palette_mode {
                                        PaletteMode::Everywhere => {
                                            (tr!("search_everywhere"), tr!("files_actions_tabs"))
                                        }
                                        PaletteMode::Recent => {
                                            (tr!("recent_files"), tr!("order_use"))
                                        }
                                        PaletteMode::Actions => {
                                            (tr!("find_action"), tr!("actions_commands"))
                                        }
                                        PaletteMode::Locations => {
                                            (tr!("recent_locations"), tr!("recent_locations_hint"))
                                        }
                                        PaletteMode::Bookmarks => {
                                            (tr!("bookmarks"), tr!("bookmarks_hint"))
                                        }
                                        PaletteMode::History => {
                                            (tr!("local_history"), tr!("local_history_hint"))
                                        }
                                        PaletteMode::Line => {
                                            (tr!("go_line"), tr!("line_line_column"))
                                        }
                                        PaletteMode::Text => (
                                            tr!("find_in_files"),
                                            match searched {
                                                None => tr!("find_in_files_hint"),
                                                Some(false) => tr!("find_in_files_searching"),
                                                Some(true) => "",
                                            },
                                        ),
                                        PaletteMode::Symbols if self.symbol_index.busy() => {
                                            (tr!("go_symbol"), tr!("reading_symbols"))
                                        }
                                        PaletteMode::Symbols => {
                                            (tr!("go_symbol"), tr!("classes_functions_project"))
                                        }
                                    };
                                    ui.label(RichText::new(title).font(ui::semibold(13.0)));
                                    let subtitle = match (text_mode, searched) {
                                        (true, Some(true)) => trf!(
                                            "find_in_files_count",
                                            count = hits.len(),
                                            more =
                                                if hits.len() >= FIND_MAX_HITS { "+" } else { "" }
                                        ),
                                        _ => subtitle.to_string(),
                                    };
                                    ui.label(
                                        RichText::new(subtitle).small().color(t.text_secondary),
                                    );
                                    if text_mode {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(tr!("find_in_files_all"))
                                                        .small()
                                                        .color(t.text_secondary),
                                                );
                                            },
                                        );
                                    }
                                });
                                ui.add_space(6.0);
                                let field = ui::search_field(
                                    ui,
                                    &mut self.palette_query,
                                    if self.palette_mode == PaletteMode::Line {
                                        tr!("line_number")
                                    } else if text_mode {
                                        tr!("find_in_files_field")
                                    } else {
                                        tr!("type_search")
                                    },
                                    width - 28.0,
                                );
                                if !field.has_focus() {
                                    field.request_focus();
                                }
                                if field.changed() {
                                    self.palette_index = 0;
                                }
                            });
                        // A line under the field, from one edge of the popup to the other.
                        let (line, _) = ui.allocate_exact_size(vec2(width, 1.0), Sense::hover());
                        ui.painter().rect_filled(line, 0.0, t.border);
                        // The list is as high as its rows, up to PALETTE_ROWS of them, and is
                        // given that height: left to take what the popup had at the frame
                        // before, it stayed as small as it was when the search began, with
                        // rows cut in two.
                        let height = if hits.is_empty() {
                            44.0
                        } else if hits.len() > PALETTE_ROWS {
                            // Whole rows: the room under the last one is scrolled to.
                            PALETTE_ROWS as f32 * ui::ROW + PALETTE_PAD
                        } else {
                            hits.len() as f32 * ui::ROW + 2.0 * PALETTE_PAD
                        };
                        ui.allocate_ui(vec2(width, height), |ui| {
                            egui::ScrollArea::vertical()
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.y = 0.0;
                                    if !hits.is_empty() {
                                        ui.add_space(PALETTE_PAD);
                                    }
                                    if hits.is_empty() {
                                        ui.add_space(12.0);
                                        ui.vertical_centered(|ui| {
                                            let empty = if text_mode && searched.is_none() {
                                                tr!("find_in_files_empty")
                                            } else if text_mode && searched == Some(false) {
                                                tr!("find_in_files_searching")
                                            } else {
                                                tr!("no_results")
                                            };
                                            ui.label(RichText::new(empty).color(t.text_secondary));
                                        });
                                        ui.add_space(12.0);
                                    }
                                    for (i, hit) in hits.iter().enumerate() {
                                        let selected = i == self.palette_index;
                                        let (rect, response) = ui::row(ui, selected);
                                        if selected && (down || up) {
                                            response.scroll_to_me(None);
                                        }
                                        let icon = Rect::from_min_size(
                                            pos2(rect.left() + 16.0, rect.center().y - 8.0),
                                            vec2(16.0, 16.0),
                                        );
                                        match (&hit.file, hit.icon) {
                                            (Some(path), _) => {
                                                egui::Image::new(self.file_icon(ui.ctx(), path))
                                                    .paint_at(ui, icon)
                                            }
                                            (None, Some(name)) => ui::paint_icon(ui, name, icon),
                                            _ => {}
                                        }
                                        // The label and its hint share the row, cut with `…`
                                        // rather than over each other or out of the popup: the
                                        // hint takes at most 45 % of it.
                                        let x = icon.right() + 8.0;
                                        let room = (rect.right() - 16.0 - x).max(0.0);
                                        let hint = ui::elided(
                                            ui,
                                            &hit.hint,
                                            FontId::proportional(12.0),
                                            t.text_secondary,
                                            room * 0.45,
                                        );
                                        let hint_w = if hit.hint.is_empty() {
                                            0.0
                                        } else {
                                            hint.size().x + 16.0
                                        };
                                        let label = match hit.mark {
                                            Some(mark) => marked(
                                                ui,
                                                &hit.label,
                                                mark,
                                                t.text,
                                                (room - hint_w).max(0.0),
                                            ),
                                            None => ui::elided(
                                                ui,
                                                &hit.label,
                                                FontId::proportional(13.0),
                                                t.text,
                                                (room - hint_w).max(0.0),
                                            ),
                                        };
                                        let painter = ui.painter().with_clip_rect(rect);
                                        painter.galley(
                                            pos2(x, rect.center().y - label.size().y / 2.0),
                                            label,
                                            t.text,
                                        );
                                        painter.galley(
                                            pos2(
                                                rect.right() - 16.0 - hint.size().x,
                                                rect.center().y - hint.size().y / 2.0,
                                            ),
                                            hint,
                                            t.text_secondary,
                                        );
                                        if response.clicked() {
                                            chosen = Some(hit.target.clone());
                                        }
                                        if response.hovered()
                                            && ui.input(|i| i.pointer.delta() != egui::Vec2::ZERO)
                                        {
                                            self.palette_index = i;
                                        }
                                    }
                                    ui.add_space(PALETTE_PAD);
                                });
                        });
                    });
            });
        let clicked_outside = ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !area.response.rect.contains(p));
        if escape || clicked_outside {
            self.show_palette = false;
        }
        if all {
            let query = self.palette_query.trim().to_string();
            self.show_palette = false;
            if !query.is_empty() {
                crate::features::search::show_all(query);
            }
            self.open_tool(&crate::features::search::TOOL_WINDOWS[0]);
        }
        if chosen.is_some() || !self.show_palette {
            self.stop_text_search();
        }
        if let Some(target) = chosen {
            self.show_palette = false;
            match target {
                Target::Action(index) => self.perform_action(index),
                Target::Appearance(toggle) => self.toggle_appearance(ctx, toggle),
                Target::Builtin(plugin, command) => self.run_builtin_command(plugin, command),
                Target::Query(plugin, command, query) => self.each_builtin(|p, ide| {
                    if p.id() == plugin {
                        p.run_query_command(command, &query, ide);
                    }
                }),
                Target::Tab(index) => self.active = index,
                Target::File(path) => self.open_file(path),
                Target::Line(line, column) => self.go_to_line(line, column),
                Target::Place(path, line) => Host::open_at(self, path, line, 0, 0),
                Target::Text(path, line, column, length) => {
                    Host::open_at(self, path, line, column, length)
                }
                Target::Version(path) => self.compare_version(&path),
            }
        }
    }

    // ---- Built-in plugins ---------------------------------------------------------------

    fn set_terminal(&mut self, show: bool) {
        self.show_terminal = show;
        if show {
            self.show_tool(&TERMINAL_TOOL);
            self.focus = Some("terminal");
        }
    }

    /// Icon of a file: the one a plugin gives to its own files, else the standard one.
    fn file_icon(&self, ctx: &egui::Context, path: &Path) -> egui::ImageSource<'static> {
        let dark = self.theme(ctx).dark;
        self.builtins
            .iter()
            .filter(|p| self.builtin_enabled(p.id()))
            .find_map(|p| {
                p.file_icon_for(path)
                    .and_then(|key| crate::icon_set::source(key, dark))
            })
            .unwrap_or_else(|| icons::file(path, dark))
    }

    /// Whether a built-in plugin runs: it is on, and so is its parent when it is a sub-plugin.
    fn builtin_enabled(&self, id: &str) -> bool {
        // The IDE's own tool windows cannot be turned off.
        let on = self.builtins.iter().any(|p| p.id() == id && p.core())
            || !self.settings.disabled_builtins.contains(id);
        on && self
            .builtin_parents
            .get(id)
            .is_none_or(|parent| self.builtin_enabled(parent))
    }

    /// Whether `id` is `ancestor` or one of its sub-plugins.
    fn builtin_within(&self, id: &str, ancestor: &str) -> bool {
        id == ancestor
            || self
                .builtin_parents
                .get(id)
                .is_some_and(|parent| self.builtin_within(parent, ancestor))
    }

    /// Reads which plugins are on in the project, from the `plugins` section of
    /// `.atelier/config.json`. A plugin it does not list yet gets its state there (with `write`):
    /// Git is `"auto"`, on while the project has a `.git` (see [`Ide::follow_auto_plugins`]);
    /// the others keep the state the settings of the IDE gave them before plugins were kept per
    /// project, on for a built-in plugin and off for an external one by default.
    fn load_project_plugins(&mut self, write: bool) {
        use crate::atelier::PluginState;
        let read = crate::atelier::plugin_states(&self.root);
        let mut states = read.clone();
        let (legacy_enabled, legacy_disabled) = &self.legacy_plugins;
        for plugin in self.builtins.iter().filter(|p| !p.core() && !p.external()) {
            let id = plugin.id();
            let automatic = id == "git" || plugin.language();
            states.builtin.entry(id.to_string()).or_insert_with(|| {
                if automatic && !legacy_disabled.contains(id) {
                    PluginState::AUTO
                } else {
                    PluginState::Set(!legacy_disabled.contains(id))
                }
            });
        }
        for plugin in &self.plugins {
            let key = self.plugin_key(&plugin.id);
            states
                .external
                .entry(plugin.id.clone())
                // A plugin installed in the IDE is on in every project until turned off there.
                .or_insert_with(|| plugin.installed || legacy_enabled.contains(&key));
        }
        self.auto_plugins = (states.builtin.iter())
            .filter(|(_, state)| **state == PluginState::AUTO)
            .map(|(id, _)| id.clone())
            .collect();
        self.project_extensions = None;
        let disabled: BTreeSet<String> = (states.builtin.clone().into_iter())
            .filter(|(id, state)| match state {
                PluginState::Set(on) => !on,
                // A language whose files are not known yet is on until they are.
                PluginState::Auto(_) => !self.auto_on(id).unwrap_or(true),
            })
            .map(|(id, _)| id)
            .collect();
        let enabled: BTreeSet<String> = (states.external.iter())
            .filter(|(_, on)| **on)
            .map(|(id, _)| self.plugin_key(id))
            .collect();
        for draft in [&mut self.settings_draft, &mut self.settings_original] {
            draft.disabled_builtins = disabled.clone();
            draft.enabled_plugins = enabled.clone();
        }
        self.settings.disabled_builtins = disabled;
        self.settings.enabled_plugins = enabled;
        if write && states != read {
            crate::atelier::set_plugin_states(&self.root, &states);
        }
        self.sync_native_plugins();
    }

    /// Loads the native plugins turned on in the project, and lets go of those turned off or
    /// whose manifest went away. Every frame: the Plugins window turns them on and off. A library
    /// that could not be loaded is tried again once the manifests are read again.
    fn sync_native_plugins(&mut self) {
        let wanted: Vec<usize> = (0..self.plugins.len())
            .filter(|&i| {
                let plugin = &self.plugins[i];
                plugin.library.is_some()
                    && !plugin.load_failed
                    && (self.settings.enabled_plugins).contains(&self.plugin_key(&plugin.id))
            })
            .collect();
        let before = self.builtins.len();
        let plugins = &self.plugins;
        self.builtins
            .retain(|p| !p.external() || wanted.iter().any(|&i| plugins[i].id == p.id()));
        let mut changed = self.builtins.len() != before;
        for i in wanted {
            let plugin = &self.plugins[i];
            let loaded = match self.builtins.iter().find(|p| p.id() == plugin.id) {
                Some(p) if p.external() => continue,
                Some(_) => Err(trf!("native_id_taken", id = plugin.id)),
                None => plugins::native::load(plugin),
            };
            match loaded {
                Ok(native) => {
                    self.builtins.push(Box::new(native));
                    changed = true;
                }
                Err(e) => {
                    self.plugins[i].load_failed = true;
                    let name = self.plugins[i].name.clone();
                    self.plugin_errors.push(e.clone());
                    builtin::Host::balloon(self, &name, e, true);
                }
            }
        }
        if changed {
            self.sync_plugin_languages();
        }
    }

    /// Writes which plugins are on in the project to `.atelier/config.json`, keeping the
    /// plugins it lists that this IDE does not know (a newer version, a removed manifest), and
    /// `"auto"` for the plugins nobody turned on or off.
    fn save_project_plugins(&self) {
        use crate::atelier::PluginState;
        if self.start_screen {
            return;
        }
        let mut states = crate::atelier::plugin_states(&self.root);
        for plugin in self.builtins.iter().filter(|p| !p.core() && !p.external()) {
            let id = plugin.id();
            let state = if self.auto_plugins.contains(id) {
                PluginState::AUTO
            } else {
                PluginState::Set(!self.settings.disabled_builtins.contains(id))
            };
            states.builtin.insert(id.to_string(), state);
        }
        for plugin in &self.plugins {
            let on = (self.settings.enabled_plugins).contains(&self.plugin_key(&plugin.id));
            states.external.insert(plugin.id.clone(), on);
        }
        crate::atelier::set_plugin_states(&self.root, &states);
    }

    /// Turns the `"auto"` plugins on and off as the project changes, once a second at most: Git
    /// comes on when a `.git` appears (`git init`, a clone into the folder) and goes off when it
    /// goes away.
    fn follow_auto_plugins(&mut self) {
        if self.start_screen
            || self.auto_plugins.is_empty()
            || self.auto_checked.elapsed() < Duration::from_secs(1)
        {
            return;
        }
        self.auto_checked = Instant::now();
        let ids: Vec<String> = self.auto_plugins.iter().cloned().collect();
        for id in ids {
            // Not known yet (the project is being read): the plugin stays as it is.
            let Some(on) = self.auto_on(&id) else {
                continue;
            };
            if on != self.settings.disabled_builtins.contains(&id) {
                continue;
            }
            self.set_builtin_enabled(&id, on);
            for draft in [&mut self.settings_draft, &mut self.settings_original] {
                if on {
                    draft.disabled_builtins.remove(&id);
                } else {
                    draft.disabled_builtins.insert(id.clone());
                }
            }
        }
    }

    /// Whether a plugin left to the IDE (`"auto"`) is on: Git while the project has a `.git`, a
    /// language while it has one of its files. None while the files of the project have not
    /// been read yet.
    fn auto_on(&mut self, id: &str) -> Option<bool> {
        if id == "git" {
            return Some(self.root.join(".git").exists());
        }
        let extensions = match self.builtins.iter().find(|p| p.id() == id) {
            Some(plugin) if !plugin.file_extensions().is_empty() => plugin.file_extensions(),
            _ => return Some(true),
        };
        let found = self.known_extensions()?;
        Some(extensions.iter().any(|e| found.contains(*e)))
    }

    /// The extensions of the files of the project, read again every 30 seconds at most, in the
    /// background: the whole project is walked, which a slow disk (a WSL distribution) takes
    /// its time to answer. None until the first reading is done; the last one meanwhile.
    fn known_extensions(&mut self) -> Option<&BTreeSet<String>> {
        use std::sync::mpsc::TryRecvError;
        if let Some((root, answer)) = &self.extensions_job {
            match answer.try_recv() {
                Ok(found) => {
                    // Another project was opened meanwhile: not its extensions.
                    if *root == self.root {
                        self.project_extensions = Some((Instant::now(), found));
                    }
                    self.extensions_job = None;
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.extensions_job = None,
            }
        }
        let stale = (self.project_extensions.as_ref())
            .is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(30));
        if stale && self.extensions_job.is_none() {
            let (tx, rx) = std::sync::mpsc::channel();
            let root = self.root.clone();
            let repaint = self.repaint.clone();
            self.extensions_job = Some((root.clone(), rx));
            std::thread::spawn(move || {
                if tx.send(project_extensions(&root)).is_ok() {
                    repaint();
                }
            });
        }
        self.project_extensions.as_ref().map(|(_, found)| found)
    }

    /// Waits for the extensions of the project being read.
    #[cfg(test)]
    fn wait_extensions(&mut self) {
        while self.known_extensions().is_none() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn set_builtin_enabled(&mut self, id: &str, enabled: bool) {
        if enabled {
            self.settings.disabled_builtins.remove(id);
            return;
        }
        self.settings.disabled_builtins.insert(id.to_string());
        // The windows of its sub-plugins close with it.
        let owned = |tool: Option<&ToolWindow>| {
            tool.is_some_and(|t| {
                self.builtins.iter().any(|p| {
                    self.builtin_within(p.id(), id) && p.tool_windows().iter().any(|w| w.id == t.id)
                })
            })
        };
        let closed = [
            owned(self.left_tool),
            owned(self.right_tool),
            owned(self.bottom_tool),
        ];
        if closed[0] {
            self.left_tool = None;
        }
        if closed[1] {
            self.right_tool = None;
        }
        if closed[2] {
            self.bottom_tool = None;
        }
    }

    /// Calls `f` on each enabled built-in plugin, with the IDE as its host. The plugins are
    /// taken out of `self` meanwhile, so `f` must not expect to find them there.
    fn each_builtin(&mut self, mut f: impl FnMut(&mut dyn BuiltinPlugin, &mut Ide)) {
        let mut builtins = std::mem::take(&mut self.builtins);
        for plugin in &mut builtins {
            if self.builtin_enabled(plugin.id()) {
                f(plugin.as_mut(), self);
            }
        }
        self.builtins = builtins;
    }

    fn tool_windows(&self) -> Vec<&'static ToolWindow> {
        self.builtins
            .iter()
            .filter(|p| self.builtin_enabled(p.id()) && p.applies())
            .flat_map(|p| p.tool_windows())
            .collect()
    }

    /// Closes the tool windows of plugins that no longer apply (another project was opened).
    fn close_missing_tools(&mut self) {
        // Every frame: nothing is listed, and nothing is looked at while no window is open.
        let gone = |tool: Option<&'static ToolWindow>| {
            tool.is_some_and(|t| {
                !(self.builtins.iter())
                    .filter(|p| self.builtin_enabled(p.id()) && p.applies())
                    .any(|p| p.tool_windows().iter().any(|w| w.id == t.id))
            })
        };
        let (left, right, bottom) = (
            gone(self.left_tool),
            gone(self.right_tool),
            gone(self.bottom_tool),
        );
        if left {
            self.left_tool = None;
        }
        if right {
            self.right_tool = None;
        }
        if bottom {
            self.bottom_tool = None;
        }
    }

    fn toggle_tool(&mut self, tool: &'static ToolWindow) {
        if self.tool_visible(tool) {
            match tool.id {
                "project" => self.show_project = false,
                "terminal" => self.show_terminal = false,
                "notifications" => self.show_notifications = false,
                _ if self.dock_of(tool) == Dock::Left => self.left_tool = None,
                _ if self.dock_of(tool) == Dock::Right => self.right_tool = None,
                _ => self.bottom_tool = None,
            }
        } else {
            self.open_tool(tool);
        }
    }

    fn open_tool(&mut self, tool: &'static ToolWindow) {
        self.show_tool(tool);
        self.focus = Some(tool.id);
    }

    /// Change markers, annotations and menu entries of the active document's gutter.
    fn gutter(&mut self) -> Gutter {
        self.gutter_of(self.active)
    }

    /// Change markers, run icons, coverage, breakpoints, annotations and menu entries of the
    /// gutter of a document: the same in every editor that shows it.
    fn gutter_of(&mut self, document: usize) -> Gutter {
        let mut gutter = Gutter::default();
        let Some(path) = self
            .documents
            .get(document)
            .filter(|d| d.loading.is_none() && !d.binary)
            .and_then(|d| d.path.clone())
        else {
            return gutter;
        };
        let enabled: Vec<bool> = self
            .builtins
            .iter()
            .map(|p| self.builtin_enabled(p.id()))
            .collect();
        for (plugin, enabled) in self.builtins.iter_mut().zip(enabled) {
            if !enabled {
                continue;
            }
            let doc = &self.documents[document];
            let text = &doc.text;
            gutter.marks.extend(plugin.line_marks(&path, text));
            gutter
                .runs
                .extend(plugin.run_marks(&path, &doc.language, text));
            if gutter.annotations.is_none() {
                gutter.annotations = plugin.annotations(&path);
            }
            if gutter.coverage.is_none() {
                gutter.coverage = plugin.coverage_marks(&path);
            }
            let id = plugin.id();
            gutter
                .commands
                .extend(plugin.gutter_commands(&path).into_iter().map(|c| (id, c)));
        }
        (gutter.breakpoints, gutter.execution_line) = self.debug_marks(document);
        gutter
    }

    /// The run icon of `line` (0-based) of a document was clicked, in any of its editors.
    fn click_run_mark(&mut self, document: usize, line: usize) {
        let Some(doc) = self.documents.get(document) else {
            return;
        };
        let Some(path) = doc.path.clone() else {
            return;
        };
        let (language, text) = (doc.language.clone(), doc.text.clone());
        self.each_builtin(|plugin, ide| {
            // A plugin may keep the marks of the last document drawn, maybe another editor's:
            // this one's first.
            plugin.run_marks(&path, &language, &text);
            plugin.run_mark(&path, line, ide);
        });
    }

    /// An entry of the gutter menu of a document was chosen, in any of its editors: the command
    /// acts on the active document, so the document is the active one while it runs.
    fn click_gutter_command(&mut self, document: usize, plugin: &str, command: &str) {
        self.with_active(document, |ide| ide.run_builtin_command(plugin, command));
    }

    /// Runs `f` with `document` as the active document, then makes the previous one active
    /// again, unless `f` opened or chose another.
    fn with_active(&mut self, document: usize, f: impl FnOnce(&mut Self)) {
        if document >= self.documents.len() {
            return;
        }
        let previous = std::mem::replace(&mut self.active, document);
        f(self);
        if self.active == document && previous < self.documents.len() {
            self.active = previous;
        }
    }

    /// The breakpoints of a document, and the line the debugged program is stopped at in it.
    fn debug_marks(&mut self, document: usize) -> (Vec<builtin::BreakMark>, Option<usize>) {
        let mut breakpoints = Vec::new();
        let mut execution_line = None;
        let Some(path) = self
            .documents
            .get(document)
            .filter(|d| d.loading.is_none() && !d.binary)
            .and_then(|d| d.path.clone())
        else {
            return (breakpoints, execution_line);
        };
        let enabled: Vec<bool> = self
            .builtins
            .iter()
            .map(|p| self.builtin_enabled(p.id()))
            .collect();
        for (plugin, enabled) in self.builtins.iter_mut().zip(enabled) {
            if enabled {
                breakpoints.extend(plugin.breakpoints(&path, &self.documents[document].text));
                execution_line = execution_line.or_else(|| plugin.execution_line(&path));
            }
        }
        (breakpoints, execution_line)
    }

    fn run_tree_command(&mut self, plugin: &str, command: &str, paths: &[PathBuf]) {
        self.each_builtin(|p, ide| {
            if p.id() == plugin {
                p.run_tree_command(command, paths, ide);
            }
        });
        self.tree.clear();
    }

    fn run_builtin_command(&mut self, plugin: &str, command: &str) {
        self.each_builtin(|p, ide| {
            if p.id() == plugin {
                p.run_command(command, ide);
            }
        });
    }

    fn run_file_command(&mut self, plugin: &str, command: &str, path: &Path) {
        self.each_builtin(|p, ide| {
            if p.id() == plugin {
                p.run_file_command(command, path, ide);
            }
        });
    }

    /// The languages the editor leaves uncolored: those every plugin that brings them is off
    /// for. A language no plugin brings is colored by the IDE itself.
    fn uncolored_languages(&self) -> Vec<&'static str> {
        let (on, off): (Vec<_>, Vec<_>) = self
            .builtins
            .iter()
            .partition(|p| self.builtin_enabled(p.id()));
        off.iter()
            .flat_map(|p| p.languages())
            .filter(|language| !on.iter().any(|p| p.languages().contains(language)))
            .copied()
            .collect()
    }

    /// Every frame: the language service is told again only when the plugins that are on are
    /// no longer the same (one was turned on or off, a native one was loaded).
    fn follow_plugin_languages(&mut self) {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        for plugin in &self.builtins {
            if self.builtin_enabled(plugin.id()) {
                plugin.id().hash(&mut hasher);
            }
        }
        let key = hasher.finish();
        if self.languages_key != Some(key) {
            self.languages_key = Some(key);
            self.sync_plugin_languages();
        }
    }

    /// Gives the language service the formatters, the JSON schemas, the linters and the formatters
    /// of files of the plugins that are on.
    fn sync_plugin_languages(&self) {
        let on = || {
            self.builtins
                .iter()
                .filter(|p| self.builtin_enabled(p.id()))
        };
        self.languages
            .set_formatters(on().flat_map(|p| p.formatters().iter().copied()).collect());
        self.languages
            .set_json_schemas(on().flat_map(|p| p.json_schemas()).collect());
        self.languages
            .set_externals(on().filter_map(|p| p.language_tools()).collect());
    }

    fn dropped_files(&mut self, ctx: &egui::Context) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        // Files of the project dragged out and back in: given up, rather than opened.
        let ours = |path: &PathBuf| {
            self.dragged_out.as_ref().is_some_and(|(set, when)| {
                when.elapsed() < Duration::from_secs(2) && set.contains(&project::simplify(path))
            })
        };
        if !dropped.is_empty() && dropped.iter().all(ours) {
            return;
        }
        for path in dropped {
            if path.is_dir() {
                self.open_project(path);
            } else {
                self.open_file(path);
            }
        }
    }
}

/// Dialog opened from the file tree.
enum TreeDialog {
    NewFolder(String),
    Rename {
        path: PathBuf,
        name: String,
    },
    Delete(Vec<PathBuf>),
    /// What a folder holds, counted while the dialog is open.
    Details(folder_details::FolderDetails),
}

/// Action chosen in the menu of an editor tab.
enum TabAction {
    /// The file of the tab in the second editor, beside (false) or under (true) the first.
    Split(usize, bool),
    /// The file of the tab in a window of its own.
    Detach(usize),
    CloseOthers(usize),
    CloseRight(usize),
    CloseAll,
    CopyPath(usize),
    Reveal(usize),
    Explorer(usize),
}

/// What the mouse is dragging in the terminal.
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// A tab, by index, onto the panes (split) or along the tab bar (reorder).
    Tab(usize),
    /// A pane, by id, onto another pane (move) or onto the tab bar (own tab).
    Pane(u64),
}

/// A shell shown in a terminal tab, and the text selected in it.
struct Pane {
    id: u64,
    term: Terminal,
    selection: crate::terminal_ui::Selection,
}

/// A terminal tab: shells split side by side or stacked, nested as in IntelliJ.
struct TerminalTab {
    root: Node<Pane>,
    /// The run configuration the tab is for, shown in place of the shell.
    title: Option<String>,
    /// Id of the pane that has the keyboard.
    active: u64,
}

impl TerminalTab {
    fn pane(&mut self) -> Option<&mut Pane> {
        let active = self.active;
        self.root.leaves_mut().into_iter().find(|p| p.id == active)
    }
    fn name(&self) -> &str {
        if let Some(title) = &self.title {
            return title;
        }
        self.root
            .leaves()
            .first()
            .map_or("", |p| p.term.shell.name.as_str())
    }
    fn count(&self) -> usize {
        self.root.leaves().len()
    }
}

/// The memory and processor use of a terminal tab: its shells and what runs in them.
fn tab_usage(tab: &TerminalTab) -> Option<String> {
    let mut total: Option<(u64, f32)> = None;
    for pane in tab.root.leaves() {
        if let Some((memory, cpu)) = pane.term.pid().and_then(crate::stats::watch) {
            let sum = total.unwrap_or((0, 0.0));
            total = Some((sum.0 + memory, sum.1 + cpu));
        }
    }
    total.map(|(memory, cpu)| crate::stats::format_usage(memory, cpu))
}

/// Where a tab dropped on `rect` goes: (stacked, before, highlighted area). The pane splits on
/// the side nearest to the pointer, as a group of the editor does on its edges.
fn drop_zone(rect: Rect, pointer: egui::Pos2) -> (bool, bool, Rect) {
    let side = groups::Side::edge(rect, pointer);
    let (stacked, before) = match side {
        groups::Side::Left => (false, true),
        groups::Side::Top => (true, true),
        groups::Side::Bottom => (true, false),
        groups::Side::Right | groups::Side::Center => (false, false),
    };
    (stacked, before, side.area(rect))
}

#[derive(Default)]
struct Gutter {
    marks: Vec<builtin::LineMark>,
    runs: Vec<builtin::RunMark>,
    breakpoints: Vec<builtin::BreakMark>,
    execution_line: Option<usize>,
    annotations: Option<String>,
    commands: Vec<(&'static str, builtin::Command)>,
    coverage: Option<std::sync::Arc<[builtin::CoverMark]>>,
}

impl Gutter {
    /// `options` with this gutter, or without it while `quiet` (distraction-free): what every
    /// editor of the document shows, the main one and those of the other groups.
    fn apply<'a>(
        &'a self,
        options: crate::editor::Options<'a>,
        quiet: bool,
    ) -> crate::editor::Options<'a> {
        crate::editor::Options {
            marks: if quiet { &[] } else { &self.marks },
            run_marks: if quiet { &[] } else { &self.runs },
            breakpoints: &self.breakpoints,
            execution_line: self.execution_line,
            annotations: self.annotations.as_deref().filter(|_| !quiet),
            gutter_commands: if quiet { &[] } else { &self.commands },
            coverage: if quiet {
                &[]
            } else {
                self.coverage.as_deref().unwrap_or(&[])
            },
            ..options
        }
    }
}

impl Host for Ide {
    fn search_everywhere(&mut self) {
        self.open_palette();
    }
    fn find_in_files(&mut self) {
        self.open_find_in_files();
    }
    fn run_active_file(&mut self) {
        self.run_file();
    }
    fn selected_run(&self) -> Option<(String, String, String)> {
        // The configurations are read when the run widget is first drawn.
        let read;
        let configs = if self.run_configs.0 == self.root {
            &self.run_configs.1
        } else {
            read = run_configs::RunConfigs::load(&self.root);
            &read
        };
        let config = configs.selected()?;
        Some((
            config.name.clone(),
            config.command.clone(),
            config.dir.clone(),
        ))
    }
    fn root(&self) -> &Path {
        &self.root
    }
    fn inspect_project(&mut self) {
        self.start_inspection();
    }
    fn inspection_progress(&self) -> Option<(usize, usize)> {
        Ide::inspection_progress(self)
    }
    fn inspect_files(&self, files: &[PathBuf]) -> Vec<builtin::Problem> {
        self.check_before_commit(files)
    }
    fn start_commit_checks(&mut self, files: &[PathBuf], checks: builtin::CommitChecks) -> bool {
        Ide::start_commit_checks(self, files, checks)
    }
    fn commit_checks_done(&mut self) -> Option<usize> {
        Ide::commit_checks_done(self)
    }
    fn problem_fixes(
        &mut self,
        files: &[PathBuf],
    ) -> crate::languages::Oneshot<Vec<builtin::ProblemFix>> {
        Ide::problem_fixes(self, files)
    }
    fn apply_fixes(&mut self, fixes: Vec<builtin::ProblemFix>) -> usize {
        Ide::apply_fixes(self, fixes)
    }
    fn active_file(&self) -> Option<PathBuf> {
        self.documents.get(self.active).and_then(|d| d.path.clone())
    }
    fn open_file(&mut self, path: PathBuf) {
        Ide::open_file(self, path);
    }
    fn open_diff(&mut self, request: crate::diff_tab::DiffRequest) {
        let tab = crate::diff_tab::DiffTab::new(request);
        // The same diff opened again comes back to its tab, as a file does.
        let title = tab.title();
        if let Some(i) = self.documents.iter().position(|d| {
            d.diff
                .as_ref()
                .is_some_and(|diff| diff.title() == title && diff.path == tab.path)
        }) {
            self.documents[i] = project::Document::diff(tab);
            self.active = i;
            return;
        }
        self.documents.push(project::Document::diff(tab));
        self.active = self.documents.len() - 1;
    }
    fn open_text(&mut self, title: String, text: String, extension: &str) {
        let doc = project::Document::virtual_text(title, text, extension);
        // The same title comes back to its tab, with the new text.
        match self
            .documents
            .iter()
            .position(|d| d.path.is_none() && d.caption.is_some() && d.caption == doc.caption)
        {
            Some(i) => {
                self.documents[i] = doc;
                self.active = i;
            }
            None => {
                self.documents.push(doc);
                self.active = self.documents.len() - 1;
            }
        }
    }
    fn run_configuration(&mut self, name: String, command: String) {
        self.run_temporary(&name, &command);
    }
    fn run_console(&mut self, name: String, command: String) {
        self.run_config(&run_configs::RunConfig::new(name, command));
    }
    fn run_in_new_terminal(&mut self, command: String) {
        self.set_terminal(true);
        self.start_terminal(None);
        self.execute(&command);
    }
    fn open_documents(&self) -> Vec<builtin::OpenDocument> {
        self.documents
            .iter()
            .enumerate()
            .map(|(index, doc)| builtin::OpenDocument {
                path: doc.path.clone(),
                title: doc.title(),
                dirty: doc.dirty(),
                active: index == self.active,
            })
            .collect()
    }
    fn editor_state(&self) -> Option<builtin::EditorSnapshot> {
        let doc = self.documents.get(self.active)?;
        let (line, column) = doc.view.position(&doc.text);
        Some(builtin::EditorSnapshot {
            path: doc.path.clone(),
            language: doc.language.clone(),
            line,
            column,
            selection: Ide::selected_text(self),
        })
    }
    fn problems(&self) -> Vec<builtin::Problem> {
        let mut out = Vec::new();
        for (index, doc) in self.documents.iter().enumerate() {
            let Some(path) = &doc.path else { continue };
            if !self.languages.assists(&doc.path, &doc.language) {
                continue;
            }
            let reference = crate::languages::DocRef {
                key: doc_key(&doc.path, index),
                path: doc.path.clone(),
                language: doc.language.clone(),
            };
            for d in self.languages.diagnostics(&reference).iter() {
                let (line, _) = crate::languages::lsp::to_position(&doc.text, d.range.start);
                let start = doc.text[..d.range.start.min(doc.text.len())]
                    .rfind('\n')
                    .map_or(0, |i| i + 1);
                let end = d
                    .range
                    .end
                    .min(doc.text.len())
                    .max(d.range.start.min(doc.text.len()));
                out.push(builtin::Problem {
                    path: path.clone(),
                    line,
                    column: doc.text[start..d.range.start.min(doc.text.len())]
                        .chars()
                        .count(),
                    length: doc.text[d.range.start.min(doc.text.len())..end]
                        .chars()
                        .count()
                        .max(1),
                    severity: match d.severity {
                        crate::languages::Severity::Error => 1,
                        crate::languages::Severity::Warning => 2,
                        crate::languages::Severity::Info => 3,
                        crate::languages::Severity::Hint => 4,
                    },
                    message: d.message.clone(),
                    source: d.source.clone(),
                });
            }
        }
        // What the language servers found in the other files of the project.
        out.extend(self.server_problems());
        // The files of the project that Inspect Code looked at, unless they are open.
        if let Some(inspection) = &self.inspection {
            out.extend(
                inspection
                    .problems
                    .iter()
                    .filter(|p| {
                        !self
                            .documents
                            .iter()
                            .any(|d| d.path.as_ref() == Some(&p.path))
                    })
                    .cloned(),
            );
        }
        out
    }
    fn open_at(&mut self, path: PathBuf, line: usize, column: usize, length: usize) {
        let place = crate::languages::Location {
            path: Some(path),
            line,
            column,
            end_line: line,
            end_column: column + length,
            preview: String::new(),
        };
        let from = self
            .documents
            .get(self.active)
            .and_then(|d| Some((d.path.clone()?, d.view.cursor)));
        match from {
            Some((path, offset)) => self.go_to(place, Some(path), offset),
            None => self.go_to(place, None, 0),
        }
    }
    fn open_project(&mut self, path: PathBuf) {
        Ide::open_project(self, path);
    }
    fn save_files(&mut self) -> bool {
        for index in 0..self.documents.len() {
            let doc = &self.documents[index];
            if doc.dirty() && doc.path.is_some() && !self.save_document(index, false) {
                return false;
            }
        }
        true
    }
    fn reload_files(&mut self) {
        let mut errors = Vec::new();
        for doc in &mut self.documents {
            if let Err(e) = doc.reload() {
                errors.push(format!("{} : {e:#}", doc.title()));
            }
        }
        if let Some(error) = errors.first() {
            self.status = trf!("error_reloading", error = error);
        }
        self.tree.clear();
        self.file_index.invalidate();
    }
    fn show_tool_window(&mut self, tool: &'static ToolWindow) {
        self.open_tool(tool);
    }
    fn notify(&mut self, message: String) {
        self.status = message;
    }
    fn balloon(&mut self, title: &str, text: String, error: bool) {
        self.push_note(title, text, error, true);
    }
    fn outline(&self) -> Option<builtin::Outline> {
        let doc = self.outline_document()?;
        Some(builtin::Outline {
            key: doc_key(&doc.path, self.active),
            path: doc.path.clone(),
            revision: doc.view.revision(),
            cursor: doc.view.cursor,
        })
    }
    fn outline_symbols(&self) -> Option<crate::languages::Oneshot<Vec<crate::languages::Symbol>>> {
        let doc = self.outline_document()?;
        if !self.languages.assists(&doc.path, &doc.language) {
            return None;
        }
        let reference = crate::languages::DocRef {
            key: doc_key(&doc.path, self.active),
            path: doc.path.clone(),
            language: doc.language.clone(),
        };
        Some(self.languages.symbols(&reference, &doc.text))
    }
    fn insert_text(&mut self, text: &str) {
        if let Some(doc) = self.documents.get_mut(self.active)
            && !doc.read_only
            && doc.diff.is_none()
        {
            let range = doc.view.selection();
            doc.view.replace_range(&mut doc.text, range, text);
        }
    }
    fn active_text(&self) -> Option<(String, std::ops::Range<usize>)> {
        let doc = self
            .documents
            .get(self.active)
            .filter(|d| d.diff.is_none())?;
        Some((doc.text.clone(), doc.view.selection()))
    }
    fn find_files(&mut self, query: &str) -> Vec<PathBuf> {
        let repaint = self.repaint.clone();
        self.file_index.refresh(&self.root, move || repaint());
        self.file_index.poll();
        (self.file_hits(&query.to_lowercase()).into_iter())
            .filter_map(|hit| hit.file)
            .collect()
    }
    fn open_ai_settings(&mut self) {
        self.open_settings(Page::AiAssistant);
    }
    fn select_in_editor(&mut self, range: std::ops::Range<usize>) {
        if let Some(doc) = self.documents.get_mut(self.active) {
            let end = range.end.min(doc.text.len());
            let start = range.start.min(end);
            if doc.text.is_char_boundary(start) && doc.text.is_char_boundary(end) {
                doc.view.select(start, end);
            }
        }
    }
    fn run_configurations(&self) -> Vec<(String, Option<crate::features::services::State>)> {
        // The configurations are read when the run widget is first drawn.
        let read;
        let configs = if self.run_configs.0 == self.root {
            &self.run_configs.1
        } else {
            read = run_configs::RunConfigs::load(&self.root);
            &read
        };
        let mut names: Vec<String> = configs
            .configurations
            .iter()
            .map(|c| c.name.clone())
            .collect();
        // A run whose temporary configuration was dropped still has its console.
        let mut others: Vec<String> = self
            .run_panes
            .keys()
            .filter(|n| !names.contains(n))
            .cloned()
            .collect();
        others.sort();
        names.extend(others);
        names
            .into_iter()
            .map(|name| {
                let state = self
                    .run_state(&name)
                    .map(run_console::RunState::service_state);
                (name, state)
            })
            .collect()
    }
    fn run_action(&mut self, name: &str, action: builtin::RunAction) {
        match action {
            builtin::RunAction::Run => self.rerun(name),
            builtin::RunAction::Stop => {
                self.stop_config(name);
            }
            builtin::RunAction::Show => self.show_run_console(name),
        }
    }
    fn plugin_services(&self) -> Vec<crate::features::services::Item> {
        self.plugin_services.clone()
    }
}

impl Ide {
    /// Debug builds only: `ATELIER_SHOT=out.png` saves a screenshot of the window and quits.
    /// `ATELIER_SHOT_CLICK=x,y` clicks there, `ATELIER_SHOT_PAGE=3` opens that page of the settings first, `ATELIER_SHOT_OPEN=file` a file, `ATELIER_SHOT_CURSOR=n` puts the caret at byte n and runs `ATELIER_SHOT_ACTION` (complete by default), `ATELIER_SHOT_COMMAND=plugin:command` runs a command of a plugin.
    #[cfg(debug_assertions)]
    fn debug_screenshot(&mut self, ctx: &egui::Context) {
        let Ok(path) = std::env::var("ATELIER_SHOT") else {
            return;
        };
        let pass = ctx.cumulative_pass_nr();
        if pass == 5
            && let Some(page) = std::env::var("ATELIER_SHOT_PAGE")
                .ok()
                .and_then(|p| p.parse().ok())
        {
            let page: usize = page;
            self.open_settings(Page::TREE[page.min(Page::TREE.len() - 1)].0);
        }
        if pass == 5
            && let Some(file) = std::env::var_os("ATELIER_SHOT_OPEN")
        {
            self.open_file(PathBuf::from(file));
        }
        if pass == 6 {
            // A command of a plugin: `markdown:markdown.visual`.
            if let Ok(command) = std::env::var("ATELIER_SHOT_COMMAND")
                && let Some((plugin, id)) = command.split_once(':')
            {
                self.run_builtin_command(plugin, id);
            }
            if std::env::var_os("ATELIER_SHOT_SEARCH").is_some() {
                self.open_tool(&crate::features::search::TOOL_WINDOWS[0]);
            }
            if std::env::var_os("ATELIER_SHOT_MCP").is_some() {
                self.mcp_offer = Some((0, crate::plugins::builtins::mcp::agents::Agent::Claude));
            }
            if std::env::var_os("ATELIER_SHOT_RUN").is_some() {
                self.run_configs().temporary("gradle build", "gradle build");
                self.open_run_dialog();
            }
            // The editor split (`right`, `down`), or the file in a window of its own (`window`).
            match std::env::var("ATELIER_SHOT_SPLIT").as_deref() {
                Ok("right") => self.split_to(false),
                Ok("down") => self.split_to(true),
                Ok("window") => self.detach(self.active, None),
                _ => {}
            }
            // Search Everywhere, with this typed in it.
            if let Ok(query) = std::env::var("ATELIER_SHOT_PALETTE") {
                self.open_palette();
                self.palette_query = query;
            }
            if let Ok(query) = std::env::var("ATELIER_SHOT_FIND_IN_FILES") {
                self.open_find_in_files();
                self.palette_query = query;
            }
            if let Ok(query) = std::env::var("ATELIER_SHOT_SYMBOLS") {
                self.open_palette_as(PaletteMode::Symbols);
                self.palette_query = query;
            }
            if std::env::var_os("ATELIER_SHOT_SESSIONS").is_some() {
                self.open_tool(&crate::plugins::builtins::mcp::TOOL_WINDOWS[0]);
            }
            if std::env::var_os("ATELIER_SHOT_TERMINAL").is_some() {
                self.set_terminal(true);
            }
            if std::env::var_os("ATELIER_SHOT_PROBLEMS").is_some() {
                self.open_tool(&crate::features::problems::TOOL_WINDOWS[0]);
            }
            if std::env::var_os("ATELIER_SHOT_PROJECTS").is_some() {
                self.open_projects_page();
            }
            // Any tool window, by its id.
            if let Ok(id) = std::env::var("ATELIER_SHOT_TOOL")
                && let Some(tool) = self.all_tools().into_iter().find(|t| t.id == id)
            {
                self.open_tool(tool);
            }
            if let Ok(query) = std::env::var("ATELIER_SHOT_FIND") {
                self.find.show(
                    Some(query),
                    std::env::var_os("ATELIER_SHOT_REPLACE").is_some(),
                );
            }
        }
        // The terminal, once its shell started, in a window of its own.
        if pass == 12 && std::env::var("ATELIER_SHOT_SPLIT").as_deref() == Ok("terminal_window") {
            self.detach_terminal(self.active_terminal, None);
        }
        // A language server needs a few seconds before it can answer.
        let slow = std::env::var_os("ATELIER_SHOT_CURSOR").is_some();
        if pass == if slow { 150 } else { 8 }
            && let Some(offset) = std::env::var("ATELIER_SHOT_CURSOR")
                .ok()
                .and_then(|o| o.parse::<usize>().ok())
            && let Some(doc) = self.documents.get_mut(self.active)
        {
            doc.view.select(offset, offset);
            let action = std::env::var("ATELIER_SHOT_ACTION").unwrap_or_default();
            if action == "rename" {
                doc.view.request_rename(&doc.text);
            } else {
                doc.view.debug_action(&action);
            }
        }
        let late = std::env::var_os("ATELIER_SHOT_DRAG").is_some()
            || std::env::var_os("ATELIER_SHOT_SHIFT").is_some();
        if pass
            == if slow {
                300
            } else if late {
                60
            } else {
                20
            }
        {
            ctx.request_screenshot(|image| {
                *SHOT.lock().unwrap_or_else(|e| e.into_inner()) = Some(image)
            });
        }
        // The pixels arrive in a callback, a frame or two later.
        static SHOT: std::sync::Mutex<Option<Arc<egui::ColorImage>>> = std::sync::Mutex::new(None);
        let image = SHOT.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(image) = image {
            let _ = image::save_buffer(
                &path,
                image.as_raw(),
                image.width() as u32,
                image.height() as u32,
                image::ColorType::Rgba8,
            );
            self.can_quit = true;
        }
        ctx.request_repaint();
    }
}

impl eframe::App for Ide {
    /// Debug builds only: `ATELIER_SHOT_CLICK=x,y` clicks there (in points) on the 10th frame.
    #[cfg(debug_assertions)]
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        // `ATELIER_SHOT_SHIFT=1` presses Shift twice: Search Everywhere.
        if std::env::var_os("ATELIER_SHOT_SHIFT").is_some() {
            raw_input.focused = true;
            let pass = ctx.cumulative_pass_nr();
            let shift = match pass {
                12 | 15 => Some(egui::Modifiers::SHIFT),
                14 | 17 => Some(egui::Modifiers::NONE),
                _ => None,
            };
            if let Some(modifiers) = shift {
                // As egui-winit: the modifiers, and the key of Shift itself.
                raw_input
                    .events
                    .push(egui::Event::ModifiersChanged(modifiers));
                raw_input.events.push(egui::Event::Key {
                    key: egui::Key::ShiftLeft,
                    physical_key: Some(egui::Key::ShiftLeft),
                    pressed: modifiers.shift,
                    repeat: false,
                    modifiers,
                });
            }
        }
        // `ATELIER_SHOT_DRAG=x1,y1,x2,y2` drags from the first point to the second.
        if let Some(v) = std::env::var("ATELIER_SHOT_DRAG").ok().and_then(|v| {
            let n: Vec<f32> = v.split(',').filter_map(|p| p.parse().ok()).collect();
            (n.len() == 4).then_some(n)
        }) {
            let (a, b) = (egui::pos2(v[0], v[1]), egui::pos2(v[2], v[3]));
            raw_input.focused = true;
            let pass = ctx.cumulative_pass_nr();
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            match pass {
                6..=9 => raw_input.events.push(egui::Event::PointerMoved(a)),
                10 => raw_input.events.push(button(a, true)),
                11..=14 => {
                    let f = (pass - 10) as f32 / 4.0;
                    raw_input
                        .events
                        .push(egui::Event::PointerMoved(a + (b - a) * f));
                }
                15..=22 => raw_input.events.push(egui::Event::PointerMoved(b)),
                // `ATELIER_SHOT_HOLD=1`: still held for the picture, to show where it would drop.
                23 if std::env::var_os("ATELIER_SHOT_HOLD").is_none() => {
                    raw_input.events.push(button(b, false))
                }
                _ => {}
            }
            return;
        }
        let Some((x, y)) = std::env::var("ATELIER_SHOT_CLICK").ok().and_then(|v| {
            let (x, y) = v.split_once(',')?;
            Some((x.parse::<f32>().ok()?, y.parse::<f32>().ok()?))
        }) else {
            return;
        };
        let pos = egui::pos2(x, y);
        raw_input.focused = true;
        let pass = ctx.cumulative_pass_nr();
        if (6..=9).contains(&pass) {
            raw_input.events.push(egui::Event::PointerMoved(pos));
        }
        if pass == 10 || pass == 12 {
            raw_input.events.push(egui::Event::PointerButton {
                pos,
                button: if std::env::var_os("ATELIER_SHOT_RIGHT").is_some() {
                    egui::PointerButton::Secondary
                } else {
                    egui::PointerButton::Primary
                },
                pressed: pass == 10,
                modifiers: egui::Modifiers::NONE,
            });
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = &ui.ctx().clone();
        #[cfg(debug_assertions)]
        self.debug_screenshot(ctx);
        self.apply_pending_nav();
        self.poll_inspection();
        // Read by the checks in the background; cheap to set at each frame.
        crate::spelling::set_check_names(!self.settings.spellcheck_names_off);
        crate::languages::json::store::set_enabled(!self.settings.remote_schemas_off);
        crate::features::ai::settings::publish(&self.settings.ai);
        self.track_recent_files();
        self.update_window_title(ctx);
        self.follow_themes(ctx);
        self.serve_command_line(ctx);
        if self.settings.recent != self.jump_list {
            self.jump_list = self.settings.recent.clone();
            crate::jump_list::publish(self.jump_list.clone(), tr!("recent_projects").into());
        }
        self.follow_auto_plugins();
        self.sync_native_plugins();
        if let Some(project) = self.pending_start.take() {
            // The project gets a window of its own and this one closes, as the Welcome window of
            // IntelliJ: resized and filled again, it flickered. Under `cargo dev` the window
            // stays, the one that is reloaded.
            let watched = std::env::var_os(crate::dev::CHILD_ENV).is_some();
            if !watched && self.open_window(project.clone()) {
                self.can_quit = true;
            } else {
                self.leave_start_screen(ctx, project);
            }
        }
        self.track_window(ctx);
        if self
            .reload
            .as_ref()
            .is_some_and(|r| r.swap(false, Ordering::SeqCst))
        {
            // Unsaved work goes into the session, so quitting without the dialog is safe.
            let result = crate::dev::session_path().map_or(Ok(()), |p| self.save_session(&p));
            if self.report(result) {
                self.pending = None;
                self.can_quit = true;
            }
        }
        self.each_builtin(|plugin, ide| plugin.update(ctx, ide));
        self.follow_plugin_languages();
        self.gist_poll(ctx);
        if ctx.input(|i| i.viewport().close_requested()) && !self.can_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.request(Pending::Quit);
        }
        if self.can_quit {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if self.start_screen {
            Self::resize_edges(ctx);
            self.start_screen_ui(ui);
            self.dialogs(ctx);
            self.balloons(ctx);
            return;
        }
        self.note_escape_owner(ctx);
        if self.pending.is_none()
            && self.project_choice.is_none()
            && !self.show_palette
            && !self.show_settings
            && !self.show_projects
            && !self.terminals.get(self.active_terminal).is_some_and(|tab| {
                tab.root.leaves().iter().any(|p| p.term.focused) && self.show_terminal
            })
        {
            self.shortcuts(ctx);
        }
        for tab in &mut self.terminals {
            for pane in tab.root.leaves_mut() {
                if pane.term.poll() {
                    ctx.request_repaint();
                }
            }
            // A shell that exits inside a split goes away, as in IntelliJ.
            while tab.count() > 1 {
                let Some(id) = tab
                    .root
                    .leaves()
                    .iter()
                    .find(|p| p.term.exited)
                    .map(|p| p.id)
                else {
                    break;
                };
                tab.root.remove(&|p: &Pane| p.id == id);
                if let Some(first) = tab.root.leaves_mut().into_iter().next()
                    && tab.active == id
                {
                    first.term.want_focus = true;
                    tab.active = first.id;
                }
            }
        }
        self.watch_runs(ctx);
        if !self.terminals.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        self.poll_loading(ctx);
        if let Some(text) = self.pending_copy.take() {
            ctx.copy_text(text);
        }
        self.watch_files(ctx);
        self.track_focus(ctx);
        self.dropped_files(ctx);
        Self::resize_edges(ctx);
        self.close_missing_tools();
        self.backdrop(ui);
        self.toolbar(ui);
        self.status_bar(ui);
        self.stripe(ui, Dock::Left);
        self.stripe(ui, Dock::Right);
        self.stripe_drag_ui(ctx);
        self.left_panel(ui);
        self.right_panel(ui);
        self.bottom_panel(ui);
        self.editor(ui);
        self.group_drag_ui(ctx);
        self.editor_windows(ctx);
        self.terminal_windows(ctx);
        self.dialogs(ctx);
        self.log_status();
        self.balloons(ctx);
        self.appearance_hint(ctx);
        self.leave_mode_on_escape(ctx);
        self.release_closed_files(ctx);
    }
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.theme_now.frame.to_normalized_gamma_f32()
    }
    /// eframe calls it every 30 seconds and on exit; the window's own state stays with eframe.
    fn save(&mut self, _storage: &mut dyn eframe::Storage) {
        if let Err(e) = self.persist_settings() {
            eprintln!("settings: {e:#}");
        }
    }
}

#[cfg(test)]
#[path = "../test/app/tests.rs"]
mod tests;

#[cfg(test)]
#[path = "../test/app/perf_probe.rs"]
mod perf_probe;
