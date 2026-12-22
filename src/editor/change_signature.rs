//! Change Signature (Ctrl+F6): a dialog to rename a function or a method and to reorder, add,
//! remove or rename its parameters; the declaration and the calls change with it.
//!
//! For Java, jdtls makes the change (`java/getChangeSignatureInfo`, then `java/getRefactorEdit`).
//! For JavaScript, TypeScript and Rust, the IDE does it with tree-sitter and the usages the
//! language finds (see [`crate::languages::change_signature`]).

use super::{EditorState, Options};
use crate::{
    languages::{
        FileEdit, Location, Oneshot, TextEdit,
        change_signature::{
            Declaration, Grammar, NewParameter, Plan, check, declaration_at, declaration_edits,
            placeholder_ranges, usage_edits, value_at_calls,
        },
        lsp::{
            Client,
            commands::{self, JavaSignature, Route},
            extras::Refactoring,
        },
        open_texts,
    },
    ui::Theme,
};
use eframe::egui::{self, Align2, Key, RichText, Ui, vec2};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// A parameter in the dialog.
#[derive(Clone, Debug, Default)]
struct Row {
    /// Its index in the declaration; None for a new one.
    origin: Option<usize>,
    /// The type (Java only: the IDE's languages have it in `text`).
    kind: String,
    /// The parameter as it is declared (`a: u32`), or its name (Java).
    text: String,
    /// What the calls give for a new parameter.
    value: String,
}

/// Who changes the signature.
enum Mode {
    /// The IDE: the declaration in a file (None: this document) with the text it was read in,
    /// and the place in this document to ask the usages at.
    Local {
        declaration: Declaration,
        path: Option<PathBuf>,
        text: String,
        origin: usize,
    },
    Java {
        client: Arc<Client>,
        context: Value,
        signature: JavaSignature,
    },
}

enum Phase {
    Editing,
    Usages(Oneshot<Vec<Location>>),
    Server(Oneshot<Result<(), String>>),
}

pub(super) struct Dialog {
    mode: Mode,
    name: String,
    rows: Vec<Row>,
    selected: Option<usize>,
    error: Option<String>,
    phase: Phase,
    /// The widget that had the keyboard, given it back when the dialog closes.
    focus: Option<egui::Id>,
}

/// What is awaited before the dialog opens.
pub(super) enum Start {
    /// The declaration of the name at the caret, asked at this offset.
    Definition(Oneshot<Vec<crate::languages::Location>>, usize),
    /// The refactorings of jdtls at the caret, among which Change Signature.
    JavaActions(Oneshot<Vec<Refactoring>>),
    /// The signature jdtls gives for its action.
    JavaInfo(Arc<Client>, Value, Oneshot<Result<JavaSignature, String>>),
}

impl Dialog {
    fn local(declaration: Declaration, path: Option<PathBuf>, text: String, origin: usize) -> Self {
        let rows = declaration
            .parameters
            .iter()
            .enumerate()
            .map(|(i, p)| Row {
                origin: Some(i),
                text: p.text.clone(),
                ..Row::default()
            })
            .collect();
        Self {
            name: declaration.name.clone(),
            mode: Mode::Local {
                declaration,
                path,
                text,
                origin,
            },
            rows,
            selected: None,
            error: None,
            phase: Phase::Editing,
            focus: None,
        }
    }

    fn java(client: Arc<Client>, context: Value, signature: JavaSignature) -> Self {
        let rows = signature
            .parameters
            .iter()
            .enumerate()
            .map(|(i, (kind, name, value))| Row {
                origin: Some(i),
                kind: kind.clone(),
                text: name.clone(),
                value: value.clone(),
            })
            .collect();
        Self {
            name: signature.name.clone(),
            mode: Mode::Java {
                client,
                context,
                signature,
            },
            rows,
            selected: None,
            error: None,
            phase: Phase::Editing,
            focus: None,
        }
    }

    fn is_java(&self) -> bool {
        matches!(self.mode, Mode::Java { .. })
    }

    fn plan(&self) -> Plan {
        Plan {
            name: self.name.trim().to_string(),
            parameters: self
                .rows
                .iter()
                .map(|row| NewParameter {
                    origin: row.origin,
                    text: if self.is_java() {
                        row.text.trim().to_string()
                    } else {
                        row.text.clone()
                    },
                    value: self.value_at_calls(row),
                })
                .collect(),
        }
    }

    /// What the calls give for a row: for a new parameter without a value, its name, which the
    /// user then sees selected at the calls of this document.
    fn value_at_calls(&self, row: &Row) -> String {
        if row.origin.is_some() {
            return row.value.clone();
        }
        let grammar = match &self.mode {
            Mode::Local { declaration, .. } => declaration.grammar,
            // jdtls wants a value; Java names its parameters like JavaScript does.
            Mode::Java { .. } => Grammar::JavaScript,
        };
        value_at_calls(&row.text, &row.value, grammar)
    }

    /// The names the calls give for new parameters without a value.
    fn placeholders(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter(|r| r.origin.is_none() && r.value.trim().is_empty())
            .map(|r| self.value_at_calls(r))
            .collect()
    }

    /// The signature as it will be, for the preview.
    fn preview(&self) -> String {
        let parameters: Vec<String> = self
            .rows
            .iter()
            .map(|row| {
                if self.is_java() {
                    format!("{} {}", row.kind.trim(), row.text.trim())
                } else {
                    row.text.trim().to_string()
                }
            })
            .collect();
        match &self.mode {
            Mode::Local { declaration, .. } => {
                let mut all: Vec<String> = declaration.receiver.iter().cloned().collect();
                all.extend(parameters);
                format!("{}({})", self.name.trim(), all.join(", "))
            }
            Mode::Java { signature, .. } => format!(
                "{} {} {}({})",
                signature.modifier,
                signature.return_type,
                self.name.trim(),
                parameters.join(", ")
            )
            .trim()
            .to_string(),
        }
    }
}

/// The edits of a change of signature made by the IDE, by file (None: this document), from the
/// usages the language found. `read` gives the text of another file: its open document's when
/// it is open, so that the edits land where that document has its text.
fn local_edits(
    declaration: &Declaration,
    declaration_path: &Option<PathBuf>,
    declaration_text: &str,
    current: &str,
    usages: &[Location],
    plan: &Plan,
    read: &dyn Fn(&Path) -> Option<String>,
) -> (Vec<FileEdit>, usize) {
    let mut files: Vec<(Option<PathBuf>, String, Vec<TextEdit>)> = vec![(
        declaration_path.clone(),
        declaration_text.to_string(),
        declaration_edits(declaration_text, declaration, plan),
    )];
    let mut calls = 0;
    let mut seen: Vec<(usize, usize)> = Vec::new();
    for usage in usages {
        let index = match files.iter().position(|(p, _, _)| *p == usage.path) {
            Some(index) => index,
            None => {
                let text = match &usage.path {
                    None => current.to_string(),
                    Some(path) => match read(path) {
                        Some(text) => text,
                        None => continue,
                    },
                };
                files.push((usage.path.clone(), text, Vec::new()));
                files.len() - 1
            }
        };
        let (path, text, edits) = &mut files[index];
        let start = usage.range_in(text).start;
        if !text[start..].starts_with(&declaration.name) {
            continue;
        }
        if *path == *declaration_path && start == declaration.name_range.start {
            continue;
        }
        // A usage found twice is changed once.
        if seen.contains(&(index, start)) {
            continue;
        }
        seen.push((index, start));
        let name = start..start + declaration.name.len();
        let found = usage_edits(text, name, declaration, plan);
        if !found.is_empty() {
            calls += 1;
        }
        edits.extend(found);
    }
    let out = files
        .into_iter()
        .filter_map(|(path, _, mut edits)| {
            // An edit inside another one is left out.
            edits.sort_by_key(|e| (e.range.start, std::cmp::Reverse(e.range.end)));
            let mut kept: Vec<TextEdit> = Vec::new();
            for edit in edits {
                if kept
                    .last()
                    .is_some_and(|last| edit.range.start < last.range.end)
                {
                    continue;
                }
                kept.push(edit);
            }
            (!kept.is_empty()).then_some(FileEdit { path, edits: kept })
        })
        .collect();
    (out, calls)
}

impl EditorState {
    /// Ctrl+F6: reads the function at the caret, or asks where the name at the caret is declared.
    pub(super) fn change_signature_start(&mut self, text: &str, opt: &Options) {
        let Some(assist) = &opt.assist else { return };
        let (service, doc) = (assist.service, &assist.doc);
        if let Some(grammar) = Grammar::of(opt.language, doc.path.as_deref()) {
            if let Some(declaration) = declaration_at(text, self.cursor, grammar) {
                let origin = declaration.name_range.start;
                self.open_signature_dialog(Dialog::local(
                    declaration,
                    None,
                    text.to_string(),
                    origin,
                ));
            } else {
                self.intel.signature_start = Some(Start::Definition(
                    service.definition(doc, text, self.cursor),
                    self.cursor,
                ));
            }
        } else if opt.language == "java" {
            self.intel.signature_start = Some(Start::JavaActions(service.refactorings(
                doc,
                text,
                self.cursor..self.cursor,
            )));
        } else {
            self.assist.message = Some(tr!("change_signature_not_supported").into());
        }
    }

    /// Change Signature from the action jdtls offered (Refactor This).
    pub(super) fn change_signature_java(&mut self, command: &Value, opt: &Options) {
        let Some(assist) = &opt.assist else { return };
        let Some((client, _)) = assist.service.lsp_target(&assist.doc) else {
            return;
        };
        let context = command["arguments"].get(1).cloned().unwrap_or(Value::Null);
        let answer = commands::java_signature(&client, context.clone());
        self.intel.signature_start = Some(Start::JavaInfo(client, context, answer));
    }

    fn open_signature_dialog(&mut self, dialog: Dialog) {
        self.assist.popup = None;
        self.assist.chooser = None;
        self.intel.signature_dialog = Some(Box::new(dialog));
    }

    /// Takes the answers awaited before the dialog opens, and the ones of the change.
    pub(super) fn change_signature_frame(&mut self, ui: &Ui, text: &str, opt: &Options) {
        let wait = || ui.ctx().request_repaint_after(Duration::from_millis(30));
        // The edits of this document made: a caret on each name given for a value at the calls.
        if self.assist.apply.is_none()
            && let Some((ranges, names)) = self.intel.signature_placeholders.take()
        {
            let carets: Vec<(usize, usize)> = ranges
                .into_iter()
                .filter(|r| {
                    text.get(r.clone())
                        .is_some_and(|t| names.iter().any(|n| n == t))
                })
                .map(|r| (r.end, r.start))
                .collect();
            if let Some((&first, rest)) = carets.split_first() {
                (self.cursor, self.anchor) = first;
                self.extras = rest.to_vec();
                self.scroll_to_cursor = true;
            }
        }
        if let Some(start) = self.intel.signature_start.take() {
            match start {
                Start::Definition(answer, at) => match answer.take() {
                    None => {
                        self.intel.signature_start = Some(Start::Definition(answer, at));
                        wait();
                    }
                    Some(places) => self.signature_from_definition(text, opt, &places, at),
                },
                Start::JavaActions(answer) => match answer.take() {
                    None => {
                        self.intel.signature_start = Some(Start::JavaActions(answer));
                        wait();
                    }
                    Some(actions) => {
                        let found = actions.iter().find_map(|a| {
                            let command = a.command.as_ref()?;
                            let (name, arguments) = commands::parts(command)?;
                            (commands::route(name, &arguments, |_| false) == Route::ChangeSignature)
                                .then(|| command.clone())
                        });
                        match found {
                            Some(command) => self.change_signature_java(&command, opt),
                            None => {
                                self.assist.message = Some(tr!("change_signature_no_method").into())
                            }
                        }
                    }
                },
                Start::JavaInfo(client, context, answer) => match answer.take() {
                    None => {
                        self.intel.signature_start = Some(Start::JavaInfo(client, context, answer));
                        wait();
                    }
                    Some(Ok(signature)) => {
                        self.open_signature_dialog(Dialog::java(client, context, signature))
                    }
                    Some(Err(message)) => self.assist.message = Some(message),
                },
            }
        }
        let Some(dialog) = &mut self.intel.signature_dialog else {
            return;
        };
        let phase = std::mem::replace(&mut dialog.phase, Phase::Editing);
        match phase {
            Phase::Editing => {}
            Phase::Usages(answer) => match answer.take() {
                None => {
                    dialog.phase = Phase::Usages(answer);
                    wait();
                }
                Some(usages) => {
                    let plan = dialog.plan();
                    let Mode::Local {
                        declaration,
                        path,
                        text: declaration_text,
                        ..
                    } = &dialog.mode
                    else {
                        return;
                    };
                    let (files, calls) = local_edits(
                        declaration,
                        path,
                        declaration_text,
                        text,
                        &usages,
                        &plan,
                        &open_texts::read,
                    );
                    let placeholders = dialog.placeholders();
                    let mut shown = Vec::new();
                    self.assist.refactoring = Some(tr!("change_signature").into());
                    for file in files {
                        match file.path {
                            None => {
                                // The names given for the values, selected once the edits are
                                // made; not the ones of the declaration.
                                let skip: Vec<_> = file
                                    .edits
                                    .iter()
                                    .filter(|e| {
                                        (path.is_none() && e.range == declaration.list)
                                            || e.new_text == plan.name
                                    })
                                    .map(|e| e.range.clone())
                                    .collect();
                                shown = placeholder_ranges(
                                    &file.edits,
                                    &skip,
                                    &placeholders,
                                    declaration.grammar.is_rust(),
                                );
                                self.assist.apply = Some(file.edits);
                            }
                            Some(path) => self.assist.file_edits.push((path, file.edits)),
                        }
                    }
                    self.assist.message = Some(if shown.is_empty() {
                        trf!("change_signature_done", calls = calls)
                    } else {
                        trf!(
                            "change_signature_placeholders",
                            calls = calls,
                            count = shown.len()
                        )
                    });
                    self.intel.signature_placeholders =
                        (!shown.is_empty()).then_some((shown, placeholders));
                    self.close_signature_dialog(ui);
                }
            },
            Phase::Server(answer) => match answer.take() {
                None => {
                    dialog.phase = Phase::Server(answer);
                    wait();
                }
                Some(Ok(())) => self.close_signature_dialog(ui),
                Some(Err(message)) => dialog.error = Some(message),
            },
        }
    }

    fn signature_from_definition(
        &mut self,
        text: &str,
        opt: &Options,
        places: &[Location],
        at: usize,
    ) {
        let Some(assist) = &opt.assist else { return };
        let found = places.first().and_then(|place| match &place.path {
            None => {
                let grammar = Grammar::of(opt.language, assist.doc.path.as_deref())?;
                let declaration = declaration_at(text, place.range_in(text).start, grammar)?;
                Some(Dialog::local(declaration, None, text.to_string(), at))
            }
            Some(path) => {
                let other = open_texts::read(path)?;
                let grammar = Grammar::of(opt.language, Some(path))?;
                let declaration = declaration_at(&other, place.range_in(&other).start, grammar)?;
                Some(Dialog::local(declaration, Some(path.clone()), other, at))
            }
        });
        match found {
            Some(dialog) => self.open_signature_dialog(dialog),
            None => self.assist.message = Some(tr!("change_signature_no_function").into()),
        }
    }

    fn close_signature_dialog(&mut self, ui: &Ui) {
        if let Some(dialog) = self.intel.signature_dialog.take()
            && let Some(id) = dialog.focus
        {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
    }

    /// The change was confirmed: asks for the usages (the IDE) or for the change (jdtls).
    fn submit_signature(&mut self, text: &str, opt: &Options) {
        let Some(assist) = &opt.assist else { return };
        let Some(dialog) = &mut self.intel.signature_dialog else {
            return;
        };
        let plan = dialog.plan();
        if let Err(message) = check(&plan) {
            dialog.error = Some(message);
            return;
        }
        dialog.error = None;
        match &dialog.mode {
            Mode::Local { origin, .. } => {
                dialog.phase = Phase::Usages(assist.service.references(&assist.doc, text, *origin));
            }
            Mode::Java {
                client,
                context,
                signature,
            } => {
                let parameters: Vec<(Option<usize>, String, String, String)> = dialog
                    .rows
                    .iter()
                    .map(|r| {
                        (
                            r.origin,
                            r.kind.trim().to_string(),
                            r.text.trim().to_string(),
                            dialog.value_at_calls(r).trim().to_string(),
                        )
                    })
                    .collect();
                if let Some(row) = parameters.iter().find(|p| p.1.is_empty()) {
                    dialog.error = Some(trf!("change_signature_no_type", name = row.2));
                    return;
                }
                let arguments =
                    commands::change_signature_arguments(signature, &plan.name, &parameters);
                dialog.phase = Phase::Server(commands::refactor_edit(
                    client,
                    commands::CHANGE_SIGNATURE,
                    context.clone(),
                    arguments,
                ));
            }
        }
    }

    /// Draws the dialog. Takes the keyboard while it is open.
    pub(super) fn change_signature_paint(&mut self, ui: &Ui, text: &str, opt: &Options) {
        let Some(dialog) = &mut self.intel.signature_dialog else {
            return;
        };
        let t: &Theme = &opt.theme;
        if dialog.focus.is_none() {
            dialog.focus = ui.ctx().memory(|m| m.focused());
        }
        let busy = !matches!(dialog.phase, Phase::Editing);
        let java = dialog.is_java();
        let mut submit = false;
        let mut cancel = ui.input(|i| i.key_pressed(Key::Escape));
        egui::Window::new(tr!("change_signature"))
            .id(egui::Id::unique("change_signature_dialog"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 90.0))
            .show(ui.ctx(), |ui| {
                ui.set_min_width(520.0);
                ui.horizontal(|ui| {
                    ui.label(tr!("change_signature_name"));
                    ui.add_enabled(
                        !busy,
                        egui::TextEdit::singleline(&mut dialog.name)
                            .font(egui::TextStyle::Monospace)
                            .desired_width(f32::INFINITY),
                    );
                });
                ui.add_space(6.0);
                ui.label(RichText::new(tr!("change_signature_parameters")).color(t.text_secondary));
                egui::Grid::new("change_signature_rows")
                    .num_columns(if java { 4 } else { 3 })
                    .spacing(vec2(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.label("");
                        if java {
                            ui.label(RichText::new(tr!("change_signature_type")).small());
                        }
                        ui.label(
                            RichText::new(if java {
                                tr!("change_signature_parameter_name")
                            } else {
                                tr!("change_signature_parameter")
                            })
                            .small(),
                        );
                        ui.label(RichText::new(tr!("change_signature_value")).small());
                        ui.end_row();
                        for (i, row) in dialog.rows.iter_mut().enumerate() {
                            if ui.radio(dialog.selected == Some(i), "").clicked() {
                                dialog.selected = Some(i);
                            }
                            let mut focused = false;
                            if java {
                                focused |= ui
                                    .add_enabled(!busy, field(&mut row.kind, 130.0))
                                    .has_focus();
                            }
                            focused |= ui
                                .add_enabled(
                                    !busy,
                                    field(&mut row.text, if java { 140.0 } else { 260.0 }),
                                )
                                .has_focus();
                            // The calls already give a value for a parameter that was there.
                            let new = row.origin.is_none();
                            let value = ui.add_enabled(!busy && new, field(&mut row.value, 160.0));
                            let value = if new {
                                value
                            } else {
                                value.on_disabled_hover_text(tr!("change_signature_value_kept"))
                            };
                            focused |= value.has_focus();
                            if focused {
                                dialog.selected = Some(i);
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(4.0);
                ui.add_enabled_ui(!busy, |ui| {
                    ui.horizontal(|ui| {
                        if ui.button(tr!("change_signature_add")).clicked() {
                            let at = dialog.selected.map_or(dialog.rows.len(), |s| s + 1);
                            dialog.rows.insert(at, Row::default());
                            dialog.selected = Some(at);
                        }
                        let selected = dialog.selected.filter(|&s| s < dialog.rows.len());
                        if ui
                            .add_enabled(
                                selected.is_some(),
                                egui::Button::new(tr!("change_signature_remove")),
                            )
                            .clicked()
                            && let Some(s) = selected
                        {
                            dialog.rows.remove(s);
                            dialog.selected =
                                (!dialog.rows.is_empty()).then(|| s.min(dialog.rows.len() - 1));
                        }
                        if ui
                            .add_enabled(
                                selected.is_some_and(|s| s > 0),
                                egui::Button::new(tr!("change_signature_up")),
                            )
                            .clicked()
                            && let Some(s) = selected
                        {
                            dialog.rows.swap(s, s - 1);
                            dialog.selected = Some(s - 1);
                        }
                        if ui
                            .add_enabled(
                                selected.is_some_and(|s| s + 1 < dialog.rows.len()),
                                egui::Button::new(tr!("change_signature_down")),
                            )
                            .clicked()
                            && let Some(s) = selected
                        {
                            dialog.rows.swap(s, s + 1);
                            dialog.selected = Some(s + 1);
                        }
                    });
                });
                ui.add_space(6.0);
                ui.label(
                    RichText::new(tr!("change_signature_preview"))
                        .small()
                        .color(t.text_secondary),
                );
                ui.label(RichText::new(dialog.preview()).monospace());
                ui.add_space(4.0);
                let hint = if java {
                    tr!("change_signature_hint_java")
                } else {
                    tr!("change_signature_hint")
                };
                ui.label(RichText::new(hint).small().color(t.text_secondary));
                if let Some(error) = &dialog.error {
                    ui.label(RichText::new(error).small().color(t.error));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if busy {
                        ui.spinner();
                    }
                    if ui
                        .add_enabled(!busy, egui::Button::new(tr!("change_signature_refactor")))
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui.button(tr!("cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if submit {
            self.submit_signature(text, opt);
        } else if cancel {
            self.close_signature_dialog(ui);
        }
    }
}

/// A field of the dialog, in the font of the code.
fn field(text: &mut String, width: f32) -> egui::TextEdit<'_> {
    egui::TextEdit::singleline(text)
        .font(egui::TextStyle::Monospace)
        .desired_width(width)
}

#[cfg(test)]
#[path = "../../test/editor/change_signature/tests.rs"]
mod tests;
