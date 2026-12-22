//! The keymap: the actions of the IDE that have a shortcut, their default bindings (the IntelliJ
//! keymap for Windows) and the bindings the user gave them in Settings > Keymap.
//!
//! A shortcut is checked by the id of its action, never by its keys:
//! `keymap::pressed(ctx, "file.save")`. The default bindings are in [`ACTIONS`], one line an
//! action, and for the tool windows in their [`ToolWindow::shortcut`] (action `window.<id>`).
//! What the user changed is [`Overrides`], kept in the settings. Menus, tooltips and Find Action
//! show [`shortcut`]: the binding in effect.
//!
//! The commands of the editor (Duplicate Line, Comment, Extend Selection, the carets, Go to
//! Declaration…) are actions too (`editor.*`, `code.*`): the editor asks [`bound`] for them.
//! Moving the caret and typing, the bookmark numbers (Ctrl+1…9), the switcher (Ctrl+Tab) and
//! double Shift are not here: they stay fixed.
//!
//! A keymap ([`KEYMAPS`]) is the default bindings of [`ACTIONS`] with those of its table on top:
//! IntelliJ for Windows and Linux (no table), IntelliJ for macOS, VS Code, Eclipse. The user
//! changes each keymap on its own: what they changed in the others is kept aside.

use crate::i18n::Text;
use crate::plugins::builtin::{Command, ToolWindow};
use eframe::egui::{self, Event, Key, Modifiers};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{
    LazyLock, RwLock,
    atomic::{AtomicU64, Ordering},
};

/// The keymap the IDE starts from: the bindings of [`ACTIONS`] as they are.
pub const INTELLIJ_WINDOWS: &str = "intellij_windows";
pub const INTELLIJ_MACOS: &str = "intellij_macos";
pub const VSCODE: &str = "vscode";
pub const ECLIPSE: &str = "eclipse";

/// The keymaps the user can choose: their id and the key of their name.
pub const KEYMAPS: [(&str, Text); 4] = [
    (INTELLIJ_WINDOWS, Text("intellij_windows")),
    (INTELLIJ_MACOS, Text("keymap.intellij_macos")),
    (VSCODE, Text("keymap.vscode")),
    (ECLIPSE, Text("keymap.eclipse")),
];

/// An action with a shortcut.
pub struct Action {
    /// Stable: the settings keep the bindings of the user by it.
    pub id: &'static str,
    /// The key of its name; a name that ends with its shortcut after two spaces is cut there.
    pub label: Text,
    /// Its bindings by default, separated by commas: `"Shift+F10, F5"`.
    pub keys: &'static str,
    /// The command of a built-in plugin it runs, `(plugin, command)`, whose menus then show the
    /// binding in effect. Empty for an action of the IDE.
    pub command: (&'static str, &'static str),
}

const fn ide(id: &'static str, label: &'static str, keys: &'static str) -> Action {
    Action {
        id,
        label: Text(label),
        keys,
        command: ("", ""),
    }
}

const fn plugin(
    id: &'static str,
    label: &'static str,
    keys: &'static str,
    plugin: &'static str,
    command: &'static str,
) -> Action {
    Action {
        id,
        label: Text(label),
        keys,
        command: (plugin, command),
    }
}

/// The actions and their default bindings, IntelliJ (Windows). A new shortcut is one line here.
pub const ACTIONS: &[Action] = &[
    ide("file.new", "new_file", "Alt+Insert"),
    ide("file.open", "open_file", ""),
    ide("file.save", "save", "Ctrl+S"),
    ide("file.save_as", "save_as", "Ctrl+Shift+S"),
    ide("file.close_tab", "close_tab", "Ctrl+F4"),
    ide("file.settings", "settings", "Ctrl+Alt+S"),
    ide(
        "file.project_structure",
        "project_structure",
        "Ctrl+Alt+Shift+S",
    ),
    ide("find.find", "find_file", "Ctrl+F"),
    ide("find.replace", "replace_dialog", "Ctrl+R"),
    ide("find.next", "keymap.find_next", "F3"),
    ide("find.previous", "keymap.find_previous", "Shift+F3"),
    plugin(
        "find.in_files",
        "search.find_project_ctrl_shift_f",
        "Ctrl+Shift+F",
        "search",
        "search.project",
    ),
    ide("navigate.find_action", "find_action", "Ctrl+Shift+A"),
    ide("navigate.file", "go_file", "Ctrl+Shift+N"),
    ide("navigate.symbol", "go_symbol", "Ctrl+N"),
    ide("navigate.line", "go_line", "Ctrl+G"),
    ide("navigate.recent_files", "recent_files", "Ctrl+E"),
    ide(
        "navigate.recent_locations",
        "recent_locations",
        "Ctrl+Shift+E",
    ),
    ide("navigate.back", "back_previous_location", "Ctrl+Alt+Left"),
    ide(
        "navigate.forward",
        "forward_next_location",
        "Ctrl+Alt+Right",
    ),
    ide("bookmarks.toggle", "toggle_bookmark", "F11"),
    ide("bookmarks.show", "show_bookmarks", "Shift+F11"),
    ide(
        "bookmarks.describe",
        "bookmark_with_description",
        "Ctrl+F11",
    ),
    plugin(
        "local_history.show_project",
        "local_history.show_project_history",
        "",
        "local_history",
        "project",
    ),
    plugin(
        "local_history.put_label",
        "local_history.put_label_dots",
        "",
        "local_history",
        "put_label",
    ),
    ide("code.reformat", "reformat_code", "Ctrl+Alt+L"),
    ide("code.reformat_file", "reformat_file", "Ctrl+Alt+Shift+L"),
    ide("code.optimize_imports", "optimize_imports", "Ctrl+Alt+O"),
    ide("code.override_methods", "override_methods", "Ctrl+O"),
    ide("code.implement_methods", "implement_methods", "Ctrl+I"),
    // In the editor only (the editor reads it from its own keys).
    ide("refactor.move", "refactor_move", "F6"),
    // The commands of the editor.
    ide("editor.undo", "undo", "Ctrl+Z"),
    ide("editor.redo", "redo", "Ctrl+Shift+Z"),
    ide("editor.duplicate", "keymap.duplicate_line", "Ctrl+D"),
    ide("editor.delete_line", "delete_line", "Ctrl+Y"),
    ide("editor.join_lines", "join_lines", "Ctrl+Shift+J"),
    ide("editor.toggle_case", "toggle_case", "Ctrl+Shift+U"),
    ide("editor.comment", "keymap.comment_line", "Ctrl+/"),
    ide(
        "editor.extend_selection",
        "keymap.extend_selection",
        "Ctrl+W",
    ),
    ide(
        "editor.shrink_selection",
        "keymap.shrink_selection",
        "Ctrl+Shift+W",
    ),
    ide("editor.move_line_up", "keymap.move_line_up", "Alt+Shift+Up"),
    ide(
        "editor.move_line_down",
        "keymap.move_line_down",
        "Alt+Shift+Down",
    ),
    ide(
        "editor.move_statement_up",
        "keymap.move_statement_up",
        "Ctrl+Shift+Up",
    ),
    ide(
        "editor.move_statement_down",
        "keymap.move_statement_down",
        "Ctrl+Shift+Down",
    ),
    ide("editor.add_next_occurrence", "add_next_occurrence", "Alt+J"),
    ide(
        "editor.unselect_occurrence",
        "keymap.unselect_occurrence",
        "Alt+Shift+J",
    ),
    ide(
        "editor.select_all_occurrences",
        "select_all_occurrences",
        "Ctrl+Alt+Shift+J",
    ),
    ide(
        "editor.column_selection",
        "column_selection",
        "Alt+Shift+Insert",
    ),
    ide("editor.collapse", "keymap.collapse", "Ctrl+-"),
    ide("editor.expand", "keymap.expand", "Ctrl+=, Ctrl+Plus"),
    ide("editor.collapse_all", "collapse_all", "Ctrl+Shift+-"),
    ide("editor.expand_all", "keymap.expand_all", "Ctrl+Shift+="),
    ide("editor.toggle_fold", "keymap.toggle_fold", "Ctrl+."),
    ide("code.completion", "code_completion", "Ctrl+Space"),
    ide(
        "code.context_actions",
        "keymap.context_actions",
        "Alt+Enter",
    ),
    ide("code.rename", "rename", "Shift+F6"),
    ide("code.declaration", "keymap.go_to_declaration", "Ctrl+B"),
    ide(
        "code.type_declaration",
        "keymap.go_to_type_declaration",
        "Ctrl+Shift+B",
    ),
    ide(
        "code.implementation",
        "keymap.go_to_implementation",
        "Ctrl+Alt+B",
    ),
    ide("code.usages", "keymap.find_usages", "Alt+F7"),
    ide("code.file_structure", "file_structure", "Ctrl+F12"),
    ide("code.next_problem", "keymap.next_problem", "F2"),
    ide(
        "code.previous_problem",
        "keymap.previous_problem",
        "Shift+F2",
    ),
    ide("code.parameter_info", "parameter_info", "Ctrl+P"),
    ide("code.quick_documentation", "quick_documentation", "Ctrl+Q"),
    ide("code.quick_definition", "quick_definition", "Ctrl+Shift+I"),
    ide("code.type_hierarchy", "keymap.type_hierarchy", "Ctrl+H"),
    ide("code.call_hierarchy", "keymap.call_hierarchy", "Ctrl+Alt+H"),
    ide("code.surround_with", "surround_with", "Ctrl+Alt+T"),
    ide("code.refactor_this", "refactor_this", "Ctrl+Alt+Shift+T"),
    ide("code.change_signature", "change_signature", "Ctrl+F6"),
    ide(
        "code.extract_variable",
        "keymap.extract_variable",
        "Ctrl+Alt+V",
    ),
    ide(
        "code.extract_constant",
        "keymap.extract_constant",
        "Ctrl+Alt+C",
    ),
    ide("code.extract_method", "keymap.extract_method", "Ctrl+Alt+M"),
    ide("code.inline", "keymap.inline_variable", "Ctrl+Alt+N"),
    // The suggestion of the AI after the caret: its keys work only while one is shown.
    ide("ai.inline.accept", "ai.inline.accept", "Tab"),
    ide(
        "ai.inline.accept_word",
        "ai.inline.accept_word",
        "Ctrl+Right",
    ),
    ide("ai.inline.dismiss", "ai.inline.dismiss", "Escape"),
    ide("ai.inline.toggle", "ai.inline.toggle", ""),
    // View > Appearance: no shortcut in IntelliJ either.
    ide(
        "view.presentation_mode",
        "appearance.toggle_presentation",
        "",
    ),
    ide(
        "view.distraction_free_mode",
        "appearance.toggle_distraction_free",
        "",
    ),
    ide("view.zen_mode", "appearance.toggle_zen", ""),
    ide("view.full_screen", "appearance.toggle_full_screen", ""),
    ide("run.run", "run_current_file", "Shift+F10, F5"),
    ide("run.stop", "stop_run", "Ctrl+F2"),
    ide("run.rerun", "keymap.rerun", "Ctrl+F5"),
    plugin(
        "run.test_at_caret",
        "testing.run_at_caret",
        "Ctrl+Shift+F10",
        "testing",
        "caret",
    ),
    plugin(
        "http.run_request",
        "http.run_request",
        "Ctrl+Enter",
        "http",
        "http.run",
    ),
    plugin(
        "run.with_coverage",
        "coverage.run_with_coverage",
        "",
        "coverage",
        "run",
    ),
    plugin("run.profile", "profiler.profile", "", "profiler", "profile"),
    // The AI actions of the editor: no shortcut, as in IntelliJ.
    plugin(
        "ai.explain",
        "ai_chat.explain_code",
        "",
        "ai_assistant",
        "ai.explain",
    ),
    plugin(
        "ai.find_problems",
        "ai_chat.find_problems",
        "",
        "ai_assistant",
        "ai.find_problems",
    ),
    plugin(
        "ai.refactor",
        "ai_chat.refactor_improve",
        "",
        "ai_assistant",
        "ai.refactor",
    ),
    plugin(
        "ai.document",
        "ai_chat.write_documentation",
        "",
        "ai_assistant",
        "ai.document",
    ),
    plugin(
        "ai.tests",
        "ai_chat.generate_tests",
        "",
        "ai_assistant",
        "ai.tests",
    ),
    plugin(
        "ai.fix",
        "ai_chat.fix_with_ai",
        "",
        "ai_assistant",
        "ai.fix",
    ),
    plugin(
        "ai.translate",
        "ai_chat.translate_language",
        "",
        "ai_assistant",
        "ai.translate",
    ),
    plugin("debug.debug", "debug", "Shift+F9", "debugging", "debug"),
    plugin(
        "debug.toggle_breakpoint",
        "toggle_line_breakpoint",
        "Ctrl+F8",
        "debugging",
        "toggle_breakpoint",
    ),
    plugin(
        "debug.view_breakpoints",
        "debugging.view_breakpoints",
        "Ctrl+Shift+F8",
        "debugging",
        "view_breakpoints",
    ),
    plugin(
        "debug.attach",
        "debugging.attach_to_process",
        "Ctrl+Alt+F5",
        "debugging",
        "attach",
    ),
    plugin(
        "debug.step_over",
        "step_over",
        "F8",
        "debugging",
        "step_over",
    ),
    plugin(
        "debug.step_into",
        "step_into",
        "F7",
        "debugging",
        "step_into",
    ),
    plugin(
        "debug.step_out",
        "step_out",
        "Shift+F8",
        "debugging",
        "step_out",
    ),
    plugin(
        "debug.resume",
        "resume_program",
        "F9",
        "debugging",
        "resume",
    ),
    plugin(
        "git.commit",
        "git.git_commit_ctrl_k",
        "Ctrl+K",
        "git",
        "git.commit",
    ),
    plugin(
        "git.push",
        "git.git_push_ctrl_shift_k",
        "Ctrl+Shift+K",
        "git",
        "git.push",
    ),
    plugin(
        "git.update",
        "git.git_update_project_ctrl_t",
        "Ctrl+T",
        "git",
        "git.update",
    ),
    plugin(
        "git.move_to_changelist",
        "git.move_to_another_changelist",
        "F6",
        "git",
        "git.move_to_changelist",
    ),
    // In the Interactive Rebase dialog: moves the commit selected.
    plugin(
        "git.rebase_up",
        "git.rebase_move_up",
        "Alt+Up",
        "git",
        "git.rebase_up",
    ),
    plugin(
        "git.rebase_down",
        "git.rebase_move_down",
        "Alt+Down",
        "git",
        "git.rebase_down",
    ),
];

/// Other commands of plugins that run an action already listed: `(plugin, command, action)`.
const COMMANDS: [(&str, &str, &str); 5] = [
    ("debugging", "stop", "run.stop"),
    ("testing", "rerun", "run.rerun"),
    ("git", "git.log", "window.git.log"),
    ("k8s", "k8s.open", "window.k8s.resources"),
    ("docker", "docker.open", "window.docker.view"),
];

/// Tool windows whose shortcut is the one of an action, which their plugin handles:
/// `(tool window, action)`.
const TOOL_ACTIONS: [(&str, &str); 1] = [("search.results", "find.in_files")];

/// A combination of keys: the modifiers and a key.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Combo {
    /// Ctrl, or Cmd on macOS.
    pub ctrl: bool,
    /// The other one: Ctrl on macOS (the keymap of IntelliJ for macOS has both), the Windows
    /// or Super key elsewhere, which egui does not tell: never pressed there.
    pub meta: bool,
    pub alt: bool,
    pub shift: bool,
    pub key: Key,
}

impl Combo {
    /// `"Ctrl+Shift+F"`, `"Alt+F12"`, `"Ctrl+`"`: the modifiers in any order and case (`Maj`
    /// for Shift), then the key.
    pub fn parse(text: &str) -> Option<Combo> {
        let mut parts: Vec<&str> = text.trim().split('+').map(str::trim).collect();
        let key = parts.pop().filter(|k| !k.is_empty())?;
        let mut combo = Combo {
            ctrl: false,
            meta: false,
            alt: false,
            shift: false,
            key: key_from_name(key)?,
        };
        for part in parts {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" | "cmd" | "command" => combo.ctrl = true,
                "meta" | "super" | "win" => combo.meta = true,
                "alt" | "option" => combo.alt = true,
                "shift" | "maj" => combo.shift = true,
                _ => return None,
            }
        }
        Some(combo)
    }

    /// The combination of a key pressed with these modifiers; none for a modifier alone.
    pub fn of(key: Key, modifiers: Modifiers) -> Option<Combo> {
        let modifier = matches!(
            key,
            Key::ShiftLeft
                | Key::ShiftRight
                | Key::ControlLeft
                | Key::ControlRight
                | Key::AltLeft
                | Key::AltRight
                | Key::SuperLeft
                | Key::SuperRight
        );
        // On macOS Cmd is the Ctrl of the keymaps, and Ctrl the other one.
        let (ctrl, meta) = if cfg!(target_os = "macos") {
            (modifiers.command || modifiers.mac_cmd, modifiers.ctrl)
        } else {
            (modifiers.ctrl || modifiers.command, false)
        };
        (!modifier).then_some(Combo {
            ctrl,
            meta,
            alt: modifiers.alt,
            shift: modifiers.shift,
            key,
        })
    }

    pub fn modifiers(self) -> Modifiers {
        let mut modifiers = Modifiers::NONE;
        if self.ctrl {
            modifiers |= Modifiers::COMMAND;
        }
        if self.meta && cfg!(target_os = "macos") {
            modifiers |= Modifiers::CTRL;
        }
        if self.alt {
            modifiers |= Modifiers::ALT;
        }
        if self.shift {
            modifiers |= Modifiers::SHIFT;
        }
        modifiers
    }

    /// In the language of the interface: `Ctrl+Maj+F` in French; on macOS, Cmd for Ctrl and
    /// Ctrl for Meta.
    pub fn display(self) -> String {
        let text = self.to_string();
        if !cfg!(target_os = "macos") {
            return crate::i18n::shortcut(&text);
        }
        let mac: Vec<&str> = (text.split('+'))
            .map(|part| match part {
                "Ctrl" => "Cmd",
                "Meta" => "Ctrl",
                other => other,
            })
            .collect();
        crate::i18n::shortcut(&mac.join("+"))
    }
}

/// With the English names, in the order IntelliJ writes them: `Ctrl+Alt+Shift+S`.
impl std::fmt::Display for Combo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (on, name) in [
            (self.ctrl, "Ctrl"),
            (self.meta, "Meta"),
            (self.alt, "Alt"),
            (self.shift, "Shift"),
        ] {
            if on {
                write!(f, "{name}+")?;
            }
        }
        f.write_str(key_name(self.key))
    }
}

fn key_name(key: Key) -> &'static str {
    match key {
        Key::Escape => "Esc",
        Key::Delete => "Del",
        Key::Plus => "Plus",
        Key::Minus => "-",
        Key::Comma => "Comma",
        // `Left`, not an arrow sign.
        Key::ArrowLeft | Key::ArrowRight | Key::ArrowUp | Key::ArrowDown => key.name(),
        _ => key.symbol_or_name(),
    }
}

fn key_from_name(name: &str) -> Option<Key> {
    match name {
        "Del" => Some(Key::Delete),
        name if name.len() == 1 => Key::from_name(&name.to_ascii_uppercase()),
        name => Key::from_name(name),
    }
}

/// The combinations of a list separated by commas; what is not one is left out.
pub fn parse_list(keys: &str) -> Vec<Combo> {
    keys.split(',').filter_map(Combo::parse).collect()
}

/// What the user changed in the keymap, kept in the settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overrides {
    /// The keymap they change (see [`KEYMAPS`]); empty for [`INTELLIJ_WINDOWS`].
    pub keymap: String,
    /// The bindings of the actions the user changed, by the id of the action, with the English
    /// names of the keys. An empty list: the action has no shortcut.
    pub bindings: BTreeMap<String, Vec<String>>,
    /// What the user changed in the other keymaps, by keymap: it comes back with them.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub others: BTreeMap<String, BTreeMap<String, Vec<String>>>,
}

impl Overrides {
    /// The keymap they change.
    pub fn keymap(&self) -> &str {
        if self.keymap.is_empty() {
            INTELLIJ_WINDOWS
        } else {
            &self.keymap
        }
    }

    /// Uses another keymap: what was changed in this one is kept aside, what was changed in
    /// that one comes back.
    pub fn choose(&mut self, keymap: &str) {
        if keymap == self.keymap() {
            return;
        }
        let mine = std::mem::take(&mut self.bindings);
        if !mine.is_empty() {
            self.others.insert(self.keymap().to_string(), mine);
        }
        self.bindings = self.others.remove(keymap).unwrap_or_default();
        self.keymap = match keymap {
            INTELLIJ_WINDOWS => String::new(),
            other => other.to_string(),
        };
    }

    /// The bindings of an action whose default ones are `default`.
    pub fn effective(&self, id: &str, default: &str) -> Vec<Combo> {
        match self.bindings.get(id) {
            Some(keys) => keys.iter().filter_map(|k| Combo::parse(k)).collect(),
            None => parse_list(default),
        }
    }

    pub fn is_modified(&self, id: &str) -> bool {
        self.bindings.contains_key(id)
    }

    /// Gives the action these bindings; bindings back to the default ones are no change.
    fn put(&mut self, id: &str, default: &str, combos: Vec<Combo>) {
        if combos == parse_list(default) {
            self.bindings.remove(id);
        } else {
            let keys = combos.iter().map(Combo::to_string).collect();
            self.bindings.insert(id.to_string(), keys);
        }
    }

    /// Adds a shortcut to an action, after the ones it has.
    pub fn add(&mut self, id: &str, default: &str, combo: Combo) {
        let mut combos = self.effective(id, default);
        if !combos.contains(&combo) {
            combos.push(combo);
        }
        self.put(id, default, combos);
    }

    pub fn remove(&mut self, id: &str, default: &str, combo: Combo) {
        let mut combos = self.effective(id, default);
        combos.retain(|c| *c != combo);
        self.put(id, default, combos);
    }

    /// The action has its default bindings again.
    pub fn reset(&mut self, id: &str) {
        self.bindings.remove(id);
    }

    pub fn reset_all(&mut self) {
        self.bindings.clear();
    }
}

/// An action as Settings > Keymap lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: String,
    pub label: String,
    /// Its default bindings.
    pub keys: &'static str,
}

/// The actions bound to `combo` other than `id`.
pub fn conflicts<'a>(
    entries: &'a [Entry],
    overrides: &Overrides,
    id: &str,
    combo: Combo,
) -> Vec<&'a Entry> {
    entries
        .iter()
        .filter(|e| e.id != id && overrides.effective(&e.id, e.keys).contains(&combo))
        .collect()
}

/// Takes the presses of `combo` out of `events`, its modifiers exactly: F8 is not Shift+F8.
pub fn consume(events: &mut Vec<Event>, combo: Combo) -> bool {
    let before = events.len();
    events.retain(|event| {
        !matches!(
            event,
            Event::Key { key, pressed: true, modifiers, .. }
                if Combo::of(*key, *modifiers) == Some(combo)
        )
    });
    events.len() != before
}

/// The name of an action without the shortcut some names end with.
fn bare(label: &str) -> &str {
    label.split_once("  ").map_or(label, |(name, _)| name)
}

// ---- The keymap in use --------------------------------------------------------------------

static CURRENT: LazyLock<RwLock<Overrides>> = LazyLock::new(Default::default);
/// The tool windows of the IDE and of its plugins.
static TOOLS: RwLock<Vec<&'static ToolWindow>> = RwLock::new(Vec::new());
/// The pass of egui in which Settings > Keymap last waited for a combination: no shortcut
/// works meanwhile.
static CAPTURE: AtomicU64 = AtomicU64::new(0);

/// Uses what the user changed in the keymap.
pub fn set(overrides: &Overrides) {
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = overrides.clone();
}

/// The tool windows that have an action `window.<id>`, with their shortcut by default.
pub fn register_tools(tools: impl IntoIterator<Item = &'static ToolWindow>) {
    let mut known = TOOLS.write().unwrap_or_else(|e| e.into_inner());
    for tool in tools {
        if !known.iter().any(|t| t.id == tool.id) {
            known.push(tool);
        }
    }
}

/// Settings > Keymap waits for a combination during this pass.
pub fn capture(ctx: &egui::Context) {
    CAPTURE.store(ctx.cumulative_pass_nr() + 1, Ordering::Relaxed);
}

fn capturing(ctx: &egui::Context) -> bool {
    let last = CAPTURE.load(Ordering::Relaxed);
    last != 0 && ctx.cumulative_pass_nr() <= last + 1
}

/// The action of a tool window: `window.<id>`, or the action whose shortcut it shows.
pub fn tool_action(tool: &ToolWindow) -> String {
    TOOL_ACTIONS
        .iter()
        .find(|(id, _)| *id == tool.id)
        .map_or_else(|| format!("window.{}", tool.id), |(_, a)| a.to_string())
}

/// The default bindings of an action in the keymap in use.
#[cfg(test)]
pub fn default_keys(id: &str) -> &'static str {
    let keymap = CURRENT
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .keymap()
        .to_string();
    default_in(&keymap, id)
}

/// The default bindings of an action in a keymap: those of its table, else those of
/// [`ACTIONS`] or of the tool window.
pub fn default_in(keymap: &str, id: &str) -> &'static str {
    if let Some((_, keys)) = table(keymap).iter().find(|(action, _)| *action == id) {
        return keys;
    }
    if let Some(action) = ACTIONS.iter().find(|a| a.id == id) {
        return action.keys;
    }
    let tools = TOOLS.read().unwrap_or_else(|e| e.into_inner());
    id.strip_prefix("window.")
        .and_then(|tool| tools.iter().find(|t| t.id == tool))
        .map_or("", |t| t.shortcut)
}

/// The bindings of an action in effect.
pub fn bindings(id: &str) -> Vec<Combo> {
    let current = CURRENT.read().unwrap_or_else(|e| e.into_inner());
    current.effective(id, default_in(current.keymap(), id))
}

/// Whether a key pressed with these modifiers is a binding of the action, for the keys a
/// widget reads from its own events (the editor's).
pub fn bound(id: &str, key: Key, modifiers: Modifiers) -> bool {
    Combo::of(key, modifiers).is_some_and(|combo| bindings(id).contains(&combo))
}

/// Whether a shortcut of the action was pressed; the key press is taken.
pub fn pressed(ctx: &egui::Context, id: &str) -> bool {
    if id.is_empty() || capturing(ctx) {
        return false;
    }
    ctx.input_mut(|i| {
        let any = i
            .events
            .iter()
            .any(|e| matches!(e, Event::Key { pressed: true, .. }));
        any && bindings(id)
            .into_iter()
            // Every binding is taken, not only the first one pressed.
            .filter(|&combo| consume(&mut i.events, combo))
            .count()
            > 0
    })
}

/// Whether the shortcut of a tool window was pressed; not for one whose shortcut is the one of
/// an action, which its plugin handles.
pub fn tool_pressed(ctx: &egui::Context, tool: &ToolWindow) -> bool {
    let id = tool_action(tool);
    id.starts_with("window.") && pressed(ctx, &id)
}

/// The first shortcut of an action, as menus show it; empty without one.
pub fn shortcut(id: &str) -> String {
    bindings(id)
        .first()
        .map(|c| c.display())
        .unwrap_or_default()
}

/// The shortcut of a tool window, for its button and the View menu.
pub fn tool_shortcut(tool: &ToolWindow) -> String {
    shortcut(&tool_action(tool))
}

/// `"Stop (Ctrl+F2)"`; the text alone when the action has no shortcut.
pub fn tip(text: &str, id: &str) -> String {
    match shortcut(id) {
        keys if keys.is_empty() => text.to_string(),
        keys => format!("{text} ({keys})"),
    }
}

/// The action a command of a plugin runs, if it has one.
pub fn command_action(plugin: &str, command: &str) -> Option<&'static str> {
    ACTIONS
        .iter()
        .find(|a| a.command == (plugin, command))
        .map(|a| a.id)
        .or_else(|| {
            COMMANDS
                .iter()
                .find(|(p, c, _)| *p == plugin && *c == command)
                .map(|(_, _, a)| *a)
        })
}

/// The name of a command of a plugin and its shortcut: the one in effect when it runs an
/// action, else the one its label ends with after two spaces.
pub fn command_label(plugin: &str, command: &Command) -> (String, String) {
    let (label, keys) = command
        .label
        .split_once("  ")
        .unwrap_or((&command.label, ""));
    let keys = match command_action(plugin, command.id) {
        Some(id) => shortcut(id),
        None => keys.trim().to_string(),
    };
    (label.to_string(), keys)
}

/// The actions Settings > Keymap lists for a keymap, with its default bindings: those of
/// [`ACTIONS`], then the tool windows.
pub fn entries(keymap: &str) -> Vec<Entry> {
    let mut all: Vec<Entry> = ACTIONS
        .iter()
        .map(|a| Entry {
            id: a.id.to_string(),
            label: bare(a.label.get()).to_string(),
            keys: default_in(keymap, a.id),
        })
        .collect();
    let tools: Vec<&ToolWindow> = TOOLS.read().unwrap_or_else(|e| e.into_inner()).clone();
    for tool in tools {
        let id = tool_action(tool);
        if id.starts_with("window.") {
            all.push(Entry {
                keys: default_in(keymap, &id),
                id,
                label: trf!("keymap.tool_window", name = tool.title.get()),
            });
        }
    }
    all
}

// ---- The other keymaps --------------------------------------------------------------------

/// The bindings a keymap gives instead of those of [`ACTIONS`]: `(action, keys)`. An action it
/// does not name keeps its binding; `""`: none.
pub fn table(keymap: &str) -> &'static [(&'static str, &'static str)] {
    match keymap {
        INTELLIJ_MACOS => MACOS_TABLE,
        VSCODE => VSCODE_TABLE,
        ECLIPSE => ECLIPSE_TABLE,
        _ => &[],
    }
}

/// IntelliJ for macOS: Ctrl is Cmd there, Meta is Ctrl.
const MACOS_TABLE: &[(&str, &str)] = &[
    ("file.new", "Ctrl+N"),
    ("file.close_tab", "Ctrl+W"),
    ("file.settings", "Ctrl+Comma"),
    ("file.project_structure", "Ctrl+;"),
    ("find.replace", "Ctrl+R"),
    ("find.next", "Ctrl+G"),
    ("find.previous", "Ctrl+Shift+G"),
    ("navigate.file", "Ctrl+Shift+O"),
    ("navigate.symbol", "Ctrl+O"),
    ("navigate.line", "Ctrl+L"),
    ("navigate.back", "Ctrl+["),
    ("navigate.forward", "Ctrl+]"),
    ("bookmarks.toggle", "F3"),
    ("bookmarks.show", "Ctrl+F3"),
    ("bookmarks.describe", "Alt+F3"),
    ("code.optimize_imports", "Meta+Alt+O"),
    ("code.override_methods", "Meta+O"),
    ("code.implement_methods", "Meta+I"),
    ("run.run", "Meta+R"),
    ("run.test_at_caret", "Meta+Shift+R"),
    ("debug.debug", "Meta+D"),
    ("debug.attach", "Meta+Alt+F5"),
    ("debug.resume", "Ctrl+Alt+R"),
    ("editor.delete_line", "Ctrl+Backspace"),
    ("editor.extend_selection", "Alt+Up"),
    ("editor.shrink_selection", "Alt+Down"),
    ("editor.add_next_occurrence", "Meta+G"),
    ("editor.unselect_occurrence", "Meta+Shift+G"),
    ("editor.select_all_occurrences", "Ctrl+Meta+G"),
    ("editor.column_selection", "Ctrl+Shift+8"),
    ("editor.join_lines", "Meta+Shift+J"),
    ("code.completion", "Meta+Space"),
    ("code.quick_documentation", "F1"),
    ("code.quick_definition", "Alt+Space"),
    ("code.type_hierarchy", "Meta+H"),
    ("code.call_hierarchy", "Meta+Alt+H"),
    ("code.refactor_this", "Meta+T"),
];

/// VS Code, as its keyboard shortcuts for Windows and Linux are.
const VSCODE_TABLE: &[(&str, &str)] = &[
    ("file.new", "Ctrl+N"),
    ("file.open", "Ctrl+O"),
    ("file.close_tab", "Ctrl+W, Ctrl+F4"),
    ("file.settings", "Ctrl+Comma"),
    ("file.project_structure", ""),
    ("find.replace", "Ctrl+H"),
    ("navigate.find_action", "Ctrl+Shift+P, F1"),
    ("navigate.file", "Ctrl+P"),
    ("navigate.symbol", "Ctrl+T"),
    ("navigate.recent_files", "Ctrl+E"),
    ("navigate.recent_locations", ""),
    ("navigate.back", "Alt+Left"),
    ("navigate.forward", "Alt+Right"),
    ("bookmarks.toggle", "Ctrl+Alt+K"),
    ("bookmarks.show", ""),
    ("bookmarks.describe", ""),
    ("code.reformat", "Alt+Shift+F"),
    ("code.reformat_file", ""),
    ("code.optimize_imports", "Alt+Shift+O"),
    ("code.override_methods", ""),
    ("code.implement_methods", ""),
    ("run.run", "Ctrl+F5"),
    ("run.stop", "Shift+F5"),
    ("run.rerun", "Ctrl+Shift+F5"),
    ("run.test_at_caret", ""),
    ("debug.debug", "F5"),
    ("debug.toggle_breakpoint", "F9"),
    ("debug.view_breakpoints", ""),
    ("debug.attach", ""),
    ("debug.step_over", "F10"),
    ("debug.step_into", "F11"),
    ("debug.step_out", "Shift+F11"),
    // F5 starts the debugger, and goes on once it stopped.
    ("debug.resume", "F5"),
    ("git.commit", ""),
    ("git.push", ""),
    ("git.update", ""),
    ("editor.redo", "Ctrl+Y, Ctrl+Shift+Z"),
    ("editor.duplicate", "Alt+Shift+Down"),
    ("editor.delete_line", "Ctrl+Shift+K"),
    ("editor.join_lines", ""),
    ("editor.toggle_case", ""),
    ("editor.extend_selection", "Alt+Shift+Right"),
    ("editor.shrink_selection", "Alt+Shift+Left"),
    ("editor.move_line_up", "Alt+Up"),
    ("editor.move_line_down", "Alt+Down"),
    ("editor.move_statement_up", ""),
    ("editor.move_statement_down", ""),
    ("editor.add_next_occurrence", "Ctrl+D"),
    ("editor.unselect_occurrence", "Ctrl+U"),
    ("editor.select_all_occurrences", "Ctrl+Shift+L"),
    ("editor.column_selection", ""),
    ("editor.collapse", "Ctrl+Shift+["),
    ("editor.expand", "Ctrl+Shift+]"),
    ("editor.collapse_all", ""),
    ("editor.expand_all", ""),
    ("editor.toggle_fold", ""),
    ("code.context_actions", "Ctrl+."),
    ("code.rename", "F2"),
    ("code.declaration", "F12"),
    ("code.type_declaration", ""),
    ("code.implementation", "Ctrl+F12"),
    ("code.usages", "Shift+F12"),
    ("code.file_structure", "Ctrl+Shift+O"),
    ("code.next_problem", "F8"),
    ("code.previous_problem", "Shift+F8"),
    ("code.parameter_info", "Ctrl+Shift+Space"),
    ("code.quick_documentation", ""),
    ("code.quick_definition", "Alt+F12"),
    ("code.type_hierarchy", ""),
    ("code.call_hierarchy", "Alt+Shift+H"),
    ("code.surround_with", ""),
    ("code.refactor_this", "Ctrl+Shift+R"),
    ("code.change_signature", ""),
    ("code.extract_variable", ""),
    ("code.extract_constant", ""),
    ("code.extract_method", ""),
    ("code.inline", ""),
    ("window.project", "Ctrl+B, Ctrl+Shift+E"),
    ("window.terminal", "Ctrl+`"),
    ("window.problems.list", "Ctrl+Shift+M"),
    ("window.git.commit", "Ctrl+Shift+G"),
    ("window.debugging.debug", "Ctrl+Shift+D"),
];

/// Eclipse.
const ECLIPSE_TABLE: &[(&str, &str)] = &[
    ("file.new", "Ctrl+N"),
    ("file.close_tab", "Ctrl+W, Ctrl+F4"),
    ("find.replace", ""),
    ("find.next", "Ctrl+K"),
    ("find.previous", "Ctrl+Shift+K"),
    ("find.in_files", "Ctrl+H"),
    ("navigate.file", "Ctrl+Shift+R"),
    ("navigate.symbol", "Ctrl+Shift+T"),
    ("navigate.line", "Ctrl+L"),
    ("navigate.recent_locations", ""),
    ("navigate.back", "Alt+Left"),
    ("navigate.forward", "Alt+Right"),
    ("bookmarks.toggle", ""),
    ("bookmarks.show", ""),
    ("bookmarks.describe", ""),
    ("code.reformat", "Ctrl+Shift+F"),
    ("code.reformat_file", ""),
    ("code.optimize_imports", "Ctrl+Shift+O"),
    ("code.override_methods", ""),
    ("code.implement_methods", ""),
    ("run.run", "Ctrl+F11"),
    ("run.test_at_caret", ""),
    ("debug.debug", "F11"),
    ("debug.toggle_breakpoint", "Ctrl+Shift+B"),
    // Move is Alt+Shift+V in Eclipse, where F6 steps over.
    ("refactor.move", "Alt+Shift+V"),
    ("git.move_to_changelist", ""),
    ("debug.step_over", "F6"),
    ("debug.step_into", "F5"),
    ("debug.step_out", "F7"),
    ("debug.resume", "F8"),
    ("git.commit", ""),
    ("git.push", ""),
    ("git.update", ""),
    ("editor.redo", "Ctrl+Y"),
    ("editor.duplicate", "Ctrl+Alt+Down"),
    ("editor.delete_line", "Ctrl+D"),
    ("editor.join_lines", "Ctrl+Alt+J"),
    ("editor.toggle_case", "Ctrl+Shift+Y"),
    ("editor.extend_selection", "Alt+Shift+Up"),
    ("editor.shrink_selection", "Alt+Shift+Down"),
    ("editor.move_line_up", "Alt+Up"),
    ("editor.move_line_down", "Alt+Down"),
    ("editor.move_statement_up", ""),
    ("editor.move_statement_down", ""),
    ("editor.add_next_occurrence", ""),
    ("editor.unselect_occurrence", ""),
    ("editor.select_all_occurrences", ""),
    ("editor.column_selection", "Alt+Shift+A"),
    ("editor.collapse", "Ctrl+-"),
    ("editor.expand", "Ctrl+Plus, Ctrl+="),
    ("editor.collapse_all", "Ctrl+Shift+/"),
    ("editor.expand_all", ""),
    ("editor.toggle_fold", ""),
    ("code.rename", "Alt+Shift+R"),
    ("code.declaration", "F3"),
    ("code.type_declaration", ""),
    ("code.implementation", ""),
    ("code.usages", "Ctrl+Shift+G"),
    ("code.file_structure", "Ctrl+O"),
    ("code.next_problem", "Ctrl+."),
    ("code.previous_problem", "Ctrl+Comma"),
    ("code.parameter_info", "Ctrl+Shift+Space"),
    ("code.quick_documentation", "F2"),
    ("code.quick_definition", ""),
    ("code.type_hierarchy", "F4"),
    ("code.call_hierarchy", "Ctrl+Alt+H"),
    ("code.surround_with", "Alt+Shift+Z"),
    ("code.refactor_this", "Alt+Shift+T"),
    ("code.change_signature", "Alt+Shift+C"),
    ("code.extract_variable", "Alt+Shift+L"),
    ("code.extract_constant", ""),
    ("code.extract_method", "Alt+Shift+M"),
    ("code.inline", "Alt+Shift+I"),
];

#[cfg(test)]
#[path = "../test/keymap/tests.rs"]
mod tests;
