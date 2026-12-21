//! Override Methods (Ctrl+O) and Implement Methods (Ctrl+I), as in IntelliJ IDEA.
//!
//! In Java, jdtls lists the methods of the supertypes of the class at the caret: the IDE shows
//! them in a dialog, the ones checked are written by jdtls where the caret is. In Rust and in
//! TypeScript and JavaScript, the server only offers a code action that writes them all: it is
//! applied at once, or chosen in a list when there are several (a class with two interfaces).
//! See [`crate::languages::lsp::members`].

use super::{
    EditorState, Options,
    assist::{Choice, Chooser, Entry},
};
use crate::languages::{
    Oneshot,
    lsp::{
        Client,
        extras::Refactoring,
        members::{self, Members, Method},
    },
};
use eframe::egui::{self, Align2, Key, RichText, Ui, vec2};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

/// What is awaited before the methods are shown or written.
pub(super) enum Start {
    /// The methods jdtls lists, for the `CodeActionParams` of the caret.
    Java {
        kind: Members,
        client: Arc<Client>,
        context: Value,
        answer: Oneshot<Result<Vec<Method>, String>>,
    },
    /// The code actions of the server that write the methods.
    Actions(Members, Oneshot<Vec<Refactoring>>),
}

/// The methods of the supertypes, to check the ones to write.
pub(super) struct Dialog {
    kind: Members,
    client: Arc<Client>,
    context: Value,
    methods: Vec<Method>,
    checked: Vec<bool>,
    adding: Option<Oneshot<Result<(), String>>>,
    error: Option<String>,
    /// The widget that had the keyboard, given it back when the dialog closes.
    focus: Option<egui::Id>,
    /// The first check box asked for the keyboard.
    focused: bool,
}

impl Dialog {
    fn new(kind: Members, client: Arc<Client>, context: Value, methods: Vec<Method>) -> Self {
        let checked = initial_checks(kind, methods.len());
        Self {
            kind,
            client,
            context,
            methods,
            checked,
            adding: None,
            error: None,
            focus: None,
            focused: false,
        }
    }
}

/// As in IntelliJ: all the methods to implement are checked, none of those to override.
pub(super) fn initial_checks(kind: Members, count: usize) -> Vec<bool> {
    vec![kind == Members::Implement; count]
}

/// The methods checked, in the order of the list.
pub(super) fn chosen(methods: &[Method], checked: &[bool]) -> Vec<Method> {
    methods
        .iter()
        .zip(checked)
        .filter(|(_, c)| **c)
        .map(|(m, _)| m.clone())
        .collect()
}

fn title(kind: Members) -> &'static str {
    match kind {
        Members::Override => tr!("override_methods"),
        Members::Implement => tr!("implement_methods"),
    }
}

fn nothing(kind: Members) -> &'static str {
    match kind {
        Members::Override => tr!("no_methods_to_override"),
        Members::Implement => tr!("no_methods_to_implement"),
    }
}

impl EditorState {
    /// Ctrl+O or Ctrl+I, from the menu or Find Action.
    pub fn request_members(&mut self, kind: Members) {
        self.intel.want = Some(super::intel::Want::Members(kind));
    }

    /// Ctrl+O or Ctrl+I: asks the language server.
    pub(super) fn members_start(&mut self, text: &str, opt: &Options, kind: Members) {
        let Some(assist) = &opt.assist else { return };
        let Some((client, uri)) = assist.service.lsp_target(&assist.doc) else {
            self.assist.message = Some(tr!("members_not_supported").into());
            return;
        };
        self.intel.members_start = Some(if opt.language == "java" {
            let context = members::code_action_params(&uri, text, self.cursor, Vec::new());
            Start::Java {
                kind,
                answer: members::java_list(&client, context.clone()),
                client,
                context,
            }
        } else {
            Start::Actions(
                kind,
                members::actions(&client, &uri, text, self.cursor, kind),
            )
        });
    }

    /// Takes the answers of the server.
    pub(super) fn members_frame(&mut self, ui: &Ui) {
        let wait = || ui.ctx().request_repaint_after(Duration::from_millis(30));
        if let Some(start) = self.intel.members_start.take() {
            match start {
                Start::Java {
                    kind,
                    client,
                    context,
                    answer,
                } => match answer.take() {
                    None => {
                        self.intel.members_start = Some(Start::Java {
                            kind,
                            client,
                            context,
                            answer,
                        });
                        wait();
                    }
                    Some(Ok(methods)) => {
                        let methods = members::methods_for(methods, kind);
                        if methods.is_empty() {
                            self.assist.message = Some(nothing(kind).into());
                        } else {
                            self.assist.popup = None;
                            self.assist.chooser = None;
                            self.intel.members_dialog =
                                Some(Box::new(Dialog::new(kind, client, context, methods)));
                        }
                    }
                    Some(Err(message)) => {
                        self.assist.message = Some(format!("{}{message}", tr!("error_prefix")))
                    }
                },
                Start::Actions(kind, answer) => match answer.take() {
                    None => {
                        self.intel.members_start = Some(Start::Actions(kind, answer));
                        wait();
                    }
                    Some(mut actions) => match actions.len() {
                        0 => self.assist.message = Some(nothing(kind).into()),
                        1 => self.apply_members_action(actions.remove(0)),
                        _ => {
                            let entries = actions
                                .into_iter()
                                .map(|action| Entry {
                                    label: action.title.clone(),
                                    detail: String::new(),
                                    kind: None,
                                    indent: 0,
                                    choice: Choice::Workspace(action),
                                })
                                .collect();
                            self.assist.popup = None;
                            self.assist.chooser = Some(Chooser::new(title(kind), entries, true));
                        }
                    },
                },
            }
        }
        let Some(dialog) = &mut self.intel.members_dialog else {
            return;
        };
        if let Some(answer) = &dialog.adding {
            match answer.take() {
                None => wait(),
                Some(Ok(())) => self.close_members_dialog(ui),
                Some(Err(message)) => {
                    dialog.adding = None;
                    dialog.error = Some(message);
                }
            }
        }
    }

    /// The changes of a code action, for this document and the others, and its command.
    fn apply_members_action(&mut self, action: Refactoring) {
        for file in action.files {
            match file.path {
                None => self.assist.apply = Some(file.edits),
                Some(path) => self.assist.file_edits.push((path, file.edits)),
            }
        }
        self.intel.command = action.command;
    }

    fn close_members_dialog(&mut self, ui: &Ui) {
        if let Some(dialog) = self.intel.members_dialog.take()
            && let Some(id) = dialog.focus
        {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
    }

    /// Draws the dialog. Takes the keyboard while it is open.
    pub(super) fn members_paint(&mut self, ui: &Ui, opt: &Options) {
        let Some(dialog) = &mut self.intel.members_dialog else {
            return;
        };
        let t = &opt.theme;
        if dialog.focus.is_none() {
            dialog.focus = ui.ctx().memory(|m| m.focused());
        }
        let busy = dialog.adding.is_some();
        let mut submit = ui.input(|i| i.key_pressed(Key::Enter));
        let mut cancel = ui.input(|i| i.key_pressed(Key::Escape));
        let heading = match dialog.kind {
            Members::Override => tr!("override_methods_title"),
            Members::Implement => tr!("implement_methods_title"),
        };
        egui::Window::new(heading)
            .id(egui::Id::unique("members_dialog"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 90.0))
            .show(ui.ctx(), |ui| {
                ui.set_min_width(420.0);
                egui::ScrollArea::vertical()
                    .max_height(380.0)
                    .show(ui, |ui| {
                        for (supertype, indexes) in members::groups(&dialog.methods) {
                            ui.label(RichText::new(supertype).color(t.text_secondary));
                            for i in indexes {
                                let label = RichText::new(dialog.methods[i].label()).monospace();
                                let response = ui.add_enabled(
                                    !busy,
                                    egui::Checkbox::new(&mut dialog.checked[i], label),
                                );
                                if !dialog.focused {
                                    dialog.focused = true;
                                    response.request_focus();
                                }
                            }
                        }
                    });
                if let Some(error) = &dialog.error {
                    ui.label(RichText::new(error).small().color(t.error));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui.button(tr!("members_select_all")).clicked() {
                            dialog.checked.iter_mut().for_each(|c| *c = true);
                        }
                        if ui.button(tr!("members_select_none")).clicked() {
                            dialog.checked.iter_mut().for_each(|c| *c = false);
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr!("cancel")).clicked() {
                            cancel = true;
                        }
                        if ui
                            .add_enabled(!busy, egui::Button::new(tr!("ok")))
                            .clicked()
                        {
                            submit = true;
                        }
                        if busy {
                            ui.spinner();
                        }
                    });
                });
            });
        if cancel {
            self.close_members_dialog(ui);
        } else if submit && !busy {
            let methods = chosen(&dialog.methods, &dialog.checked);
            if methods.is_empty() {
                self.close_members_dialog(ui);
            } else {
                dialog.error = None;
                dialog.adding = Some(members::java_add(
                    &dialog.client,
                    dialog.context.clone(),
                    &methods,
                    title(dialog.kind).trim_end_matches('…'),
                ));
            }
        }
    }
}

#[cfg(test)]
#[path = "../../test/editor/members/tests.rs"]
mod tests;
