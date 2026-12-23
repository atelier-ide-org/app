//! The commands of the editor that are actions of the keymap (`editor.*`, and the refactorings
//! of the IDE among `code.*`): the keys of the keymap in use run them, not fixed keys. Moving the
//! caret and typing stay fixed, in `key_core`; the commands of the language servers are asked
//! for in `assist_key` and `intel_key`, by their actions too.

use super::{EditorState, refactor::Native};
use crate::keymap;
use eframe::egui::{self, Key, Modifiers};

/// A command of the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Command {
    Undo,
    Redo,
    Duplicate,
    DeleteLine,
    JoinLines,
    ToggleCase,
    Comment,
    ExtendSelection,
    ShrinkSelection,
    MoveLine { up: bool },
    MoveStatement { up: bool },
    AddNextOccurrence,
    UnselectOccurrence,
    SelectAllOccurrences,
    ColumnSelection,
    Collapse,
    Expand,
    CollapseAll,
    ExpandAll,
    ToggleFold,
    SurroundWith,
    Refactor(Native),
}

/// The commands and their actions, in the order a key is matched.
pub(super) const COMMANDS: [(&str, Command); 27] = [
    ("editor.undo", Command::Undo),
    ("editor.redo", Command::Redo),
    ("editor.duplicate", Command::Duplicate),
    ("editor.delete_line", Command::DeleteLine),
    ("editor.join_lines", Command::JoinLines),
    ("editor.toggle_case", Command::ToggleCase),
    ("editor.comment", Command::Comment),
    ("editor.extend_selection", Command::ExtendSelection),
    ("editor.shrink_selection", Command::ShrinkSelection),
    ("editor.move_line_up", Command::MoveLine { up: true }),
    ("editor.move_line_down", Command::MoveLine { up: false }),
    (
        "editor.move_statement_up",
        Command::MoveStatement { up: true },
    ),
    (
        "editor.move_statement_down",
        Command::MoveStatement { up: false },
    ),
    ("editor.add_next_occurrence", Command::AddNextOccurrence),
    ("editor.unselect_occurrence", Command::UnselectOccurrence),
    (
        "editor.select_all_occurrences",
        Command::SelectAllOccurrences,
    ),
    ("editor.column_selection", Command::ColumnSelection),
    ("editor.collapse", Command::Collapse),
    ("editor.expand", Command::Expand),
    ("editor.collapse_all", Command::CollapseAll),
    ("editor.expand_all", Command::ExpandAll),
    ("editor.toggle_fold", Command::ToggleFold),
    ("code.surround_with", Command::SurroundWith),
    (
        "code.extract_variable",
        Command::Refactor(Native::ExtractVariable),
    ),
    (
        "code.extract_constant",
        Command::Refactor(Native::ExtractConstant),
    ),
    (
        "code.extract_method",
        Command::Refactor(Native::ExtractMethod),
    ),
    ("code.inline", Command::Refactor(Native::InlineVariable)),
];

/// The command a key pressed with these modifiers is bound to in the keymap in use.
pub(super) fn bound(key: Key, modifiers: Modifiers) -> Option<Command> {
    COMMANDS
        .iter()
        .find(|(id, _)| keymap::bound(id, key, modifiers))
        .map(|(_, command)| *command)
}

impl Command {
    /// Whether it leaves the text as it is: a read-only editor runs it.
    pub(super) fn reads_only(self) -> bool {
        matches!(
            self,
            Command::ExtendSelection
                | Command::ShrinkSelection
                | Command::Collapse
                | Command::Expand
                | Command::CollapseAll
                | Command::ExpandAll
                | Command::ToggleFold
        )
    }

    /// Whether it works with several carets: they stay; the others are for the primary one.
    pub(super) fn keeps_carets(self) -> bool {
        matches!(
            self,
            Command::Undo
                | Command::Redo
                | Command::AddNextOccurrence
                | Command::UnselectOccurrence
                | Command::SelectAllOccurrences
                | Command::ColumnSelection
        )
    }
}

/// What a read-only editor does with a key that is a command: Some(whether it takes it), none
/// for a key that is no command.
pub(super) fn read_only_allows(key: Key, modifiers: Modifiers) -> Option<bool> {
    bound(key, modifiers).map(Command::reads_only)
}

/// A press of the first key of an action, for the menu of the text, and its shortcut as shown;
/// none when the action has no key the window can be told of.
pub(super) fn press_of(id: &str) -> Option<(String, egui::Event)> {
    let combo = *keymap::bindings(id).first()?;
    if combo.meta && !cfg!(target_os = "macos") {
        return None;
    }
    Some((
        combo.display(),
        egui::Event::Key {
            key: combo.key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: combo.modifiers(),
        },
    ))
}

impl EditorState {
    /// Runs the command a key is bound to. Some(whether the text changed) when it was one.
    pub(super) fn editor_command(
        &mut self,
        text: &mut String,
        language: &str,
        key: Key,
        modifiers: Modifiers,
    ) -> Option<bool> {
        let command = bound(key, modifiers)?;
        Some(self.run_editor_command(text, language, command))
    }

    /// Runs a command of the editor. Whether the text changed.
    pub(super) fn run_editor_command(
        &mut self,
        text: &mut String,
        language: &str,
        command: Command,
    ) -> bool {
        match command {
            Command::Undo => return self.undo(text),
            Command::Redo => return self.redo(text),
            Command::Duplicate => self.duplicate(text),
            Command::DeleteLine => self.delete_line(text),
            Command::JoinLines => self.join_lines(text),
            Command::ToggleCase => self.toggle_case(text),
            Command::Comment => self.toggle_comment(text, language),
            Command::MoveLine { up } => self.move_lines(text, up),
            Command::MoveStatement { up } => self.move_statement(text, up),
            Command::Refactor(which) => self.run_native(text, language, which),
            Command::ExtendSelection => {
                self.extend_selection(text);
                return false;
            }
            Command::ShrinkSelection => {
                self.shrink_selection();
                return false;
            }
            Command::AddNextOccurrence => {
                self.add_next_occurrence(text);
                return false;
            }
            Command::UnselectOccurrence => {
                self.unselect_occurrence();
                return false;
            }
            Command::SelectAllOccurrences => {
                self.select_all_occurrences(text);
                return false;
            }
            Command::ColumnSelection => {
                self.toggle_column_mode();
                return false;
            }
            Command::Collapse | Command::Expand => {
                self.fold_caret(command == Command::Collapse);
                return false;
            }
            Command::CollapseAll | Command::ExpandAll => {
                self.fold_all(command == Command::CollapseAll);
                return false;
            }
            Command::ToggleFold => {
                let line = self.line_of(self.cursor);
                let collapse = self.folded_at(line).is_none();
                self.fold_caret(collapse);
                return false;
            }
            Command::SurroundWith => {
                self.open_surround(text, language);
                return false;
            }
        }
        true
    }
}
