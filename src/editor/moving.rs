//! Move (F6) for Java: a dialog to choose where a class, a static member or an instance method
//! goes, among the places jdtls gives (see [`crate::languages::lsp::moving`]). jdtls makes the
//! changes; they come back to the window like the ones it sends, the open files changing in their
//! editor.

use super::{EditorState, Options};
use crate::{
    languages::{
        Oneshot,
        lsp::{
            Client,
            commands::{self, Route},
            extras::Refactoring,
            moving::{
                self, Destination, MoveKind, MoveRequest, classes, destinations, matching,
                request_from_arguments, resource_request, typed_class,
            },
        },
    },
    ui::Theme,
};
use eframe::egui::{self, Align2, Key, RichText, Ui, vec2};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

/// What F6 waits for before the dialog opens: the refactorings of jdtls at the caret, among which
/// a move, and the file to move when there is none.
pub(super) struct Start {
    actions: Oneshot<Vec<Refactoring>>,
    client: Arc<Client>,
    uri: String,
}

pub(super) struct Dialog {
    client: Arc<Client>,
    request: MoveRequest,
    destinations: Vec<Destination>,
    /// The places jdtls is asked for.
    loading: Option<Oneshot<Result<Vec<Destination>, String>>>,
    /// The classes searched for a static member, and the text they were searched with.
    search: Option<Oneshot<Vec<Destination>>>,
    searched: String,
    filter: String,
    /// The index of the chosen place in `destinations`.
    selected: Option<usize>,
    update_references: bool,
    error: Option<String>,
    running: Option<Oneshot<Result<(), String>>>,
    /// The widget that had the keyboard, given it back when the dialog closes.
    focus: Option<egui::Id>,
    opened: bool,
}

#[derive(Default)]
pub(super) struct MoveState {
    start: Option<Start>,
    dialog: Option<Box<Dialog>>,
}

/// The first move among the refactorings of jdtls, as the command that asks for it.
fn move_command(actions: &[Refactoring]) -> Option<Value> {
    actions.iter().find_map(|a| {
        let command = a.command.as_ref()?;
        let (name, arguments) = commands::parts(command)?;
        (commands::route(name, &arguments, |_| false) == Route::Move).then(|| command.clone())
    })
}

/// Whether jdtls offers a move among its refactorings (Refactor This lists it then, not the
/// IDE's own entry).
pub(super) fn offers_move(actions: &[Refactoring]) -> bool {
    move_command(actions).is_some()
}

impl Dialog {
    fn new(client: Arc<Client>, request: MoveRequest) -> Self {
        let loading = request
            .kind
            .lists_destinations()
            .then(|| destinations(&client, &request));
        Self {
            client,
            request,
            destinations: Vec::new(),
            loading,
            search: None,
            searched: String::new(),
            filter: String::new(),
            selected: None,
            update_references: true,
            error: None,
            running: None,
            focus: None,
            opened: false,
        }
    }

    fn busy(&self) -> bool {
        self.running.is_some()
    }

    /// The places the filter keeps.
    fn shown(&self) -> Vec<usize> {
        if self.request.kind.lists_destinations() {
            matching(&self.destinations, &self.filter)
        } else {
            // The classes were searched with the filter already.
            (0..self.destinations.len()).collect()
        }
    }

    /// The place to move to: the chosen one, or the only one the filter keeps.
    fn chosen(&self) -> Option<&Destination> {
        let shown = self.shown();
        match self.selected.filter(|s| shown.contains(s)) {
            Some(s) => self.destinations.get(s),
            None if shown.len() == 1 => self.destinations.get(shown[0]),
            None => None,
        }
    }

    /// Takes the answers of jdtls, and searches the classes again when the filter changed.
    /// Whether the move is made.
    fn frame(&mut self) -> bool {
        if let Some(answer) = &self.loading {
            match answer.take() {
                Some(Ok(found)) => {
                    self.loading = None;
                    if found.is_empty() {
                        self.error = Some(tr!("move_no_destination").into());
                    }
                    self.destinations = found;
                }
                Some(Err(message)) => {
                    self.loading = None;
                    self.error = Some(message);
                }
                None => {}
            }
        }
        if !self.request.kind.lists_destinations() {
            let query = self.filter.trim().to_string();
            if query != self.searched && self.search.is_none() {
                self.searched = query.clone();
                self.search = (!query.is_empty()).then(|| classes(&self.client, &query));
                if query.is_empty() {
                    self.destinations.clear();
                    self.selected = None;
                }
            }
            if let Some(found) = self.search.as_ref().and_then(Oneshot::take) {
                self.search = None;
                // A qualified name typed in full is the first choice, once.
                let mut list: Vec<Destination> = typed_class(&self.searched)
                    .filter(|t| {
                        self.searched.contains('.') && !found.iter().any(|f| f.value == t.value)
                    })
                    .into_iter()
                    .collect();
                list.extend(found);
                self.destinations = list;
                self.selected = None;
            }
        }
        match self.running.as_ref().and_then(Oneshot::take) {
            Some(Ok(())) => {
                self.running = None;
                true
            }
            Some(Err(message)) => {
                self.running = None;
                self.error = Some(message);
                false
            }
            None => false,
        }
    }

    fn submit(&mut self) {
        let Some(destination) = self.chosen().cloned() else {
            self.error = Some(tr!("move_choose").into());
            return;
        };
        self.error = None;
        self.running = Some(moving::run(
            &self.client,
            &self.request,
            &destination.value,
            self.update_references,
        ));
    }
}

impl EditorState {
    /// F6: asks jdtls for its refactorings at the caret, to find a move among them.
    pub(super) fn move_start(&mut self, text: &str, opt: &Options) {
        let Some(assist) = &opt.assist else { return };
        if opt.language != "java" {
            self.assist.message = Some(tr!("move_not_supported").into());
            return;
        }
        let Some((client, uri)) = assist.service.lsp_target(&assist.doc) else {
            self.assist.message = Some(tr!("move_not_supported").into());
            return;
        };
        let selection = self.selection();
        let range = if selection.is_empty() {
            let word = self.word_at(text, self.cursor);
            if word.is_empty() {
                self.cursor..self.cursor
            } else {
                word
            }
        } else {
            selection
        };
        self.intel.moving.start = Some(Start {
            actions: assist.service.refactorings(&assist.doc, text, range),
            client,
            uri,
        });
    }

    /// Move from the action jdtls offered (Refactor This).
    pub(super) fn move_from_command(&mut self, command: &Value, opt: &Options) {
        let Some(assist) = &opt.assist else { return };
        let Some((client, _)) = assist.service.lsp_target(&assist.doc) else {
            return;
        };
        let request =
            commands::parts(command).and_then(|(_, arguments)| request_from_arguments(&arguments));
        match request {
            Some(request) => self.open_move_dialog(Dialog::new(client, request)),
            None => self.assist.message = Some(tr!("move_nothing").into()),
        }
    }

    fn open_move_dialog(&mut self, dialog: Dialog) {
        self.assist.popup = None;
        self.assist.chooser = None;
        self.intel.moving.dialog = Some(Box::new(dialog));
    }

    fn close_move_dialog(&mut self, ui: &Ui) {
        if let Some(dialog) = self.intel.moving.dialog.take()
            && let Some(id) = dialog.focus
        {
            ui.ctx().memory_mut(|m| m.request_focus(id));
        }
    }

    /// Takes the answers awaited before the dialog opens, and the ones of the dialog.
    pub(super) fn move_frame(&mut self, ui: &Ui) {
        let wait = || ui.ctx().request_repaint_after(Duration::from_millis(30));
        if let Some(start) = self.intel.moving.start.take() {
            match start.actions.take() {
                None => {
                    self.intel.moving.start = Some(start);
                    wait();
                }
                Some(actions) => {
                    let request = move_command(&actions)
                        .and_then(|command| {
                            commands::parts(&command)
                                .and_then(|(_, arguments)| request_from_arguments(&arguments))
                        })
                        // No member to move at the caret: the class of the file.
                        .unwrap_or_else(|| resource_request(&start.uri));
                    self.open_move_dialog(Dialog::new(start.client, request));
                }
            }
        }
        let Some(dialog) = &mut self.intel.moving.dialog else {
            return;
        };
        let done = dialog.frame();
        if dialog.loading.is_some() || dialog.search.is_some() || dialog.running.is_some() {
            wait();
        }
        if done {
            self.close_move_dialog(ui);
        }
    }

    /// Draws the dialog.
    pub(super) fn move_paint(&mut self, ui: &Ui, opt: &Options) {
        let Some(dialog) = &mut self.intel.moving.dialog else {
            return;
        };
        let t: &Theme = &opt.theme;
        if dialog.focus.is_none() {
            dialog.focus = ui.ctx().memory(|m| m.focused());
        }
        let busy = dialog.busy();
        let shown = dialog.shown();
        let mut submit = ui.input(|i| i.key_pressed(Key::Enter)) && !busy;
        let mut cancel = ui.input(|i| i.key_pressed(Key::Escape));
        // Up and Down go through the list while the filter has the keyboard.
        let step = ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                1
            } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                -1
            } else {
                0
            }
        });
        if step != 0 && !shown.is_empty() {
            let at = dialog
                .selected
                .and_then(|s| shown.iter().position(|&i| i == s));
            let next = match at {
                None => 0,
                Some(at) => (at as isize + step).clamp(0, shown.len() as isize - 1) as usize,
            };
            dialog.selected = Some(shown[next]);
        }
        let label = match dialog.request.kind {
            MoveKind::Resource => tr!("move_to_package"),
            MoveKind::StaticMember => tr!("move_to_class"),
            MoveKind::InstanceMethod => tr!("move_to_target"),
        };
        egui::Window::new(trf!("move_title", name = dialog.request.name))
            .id(egui::Id::unique("move_dialog"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_TOP, vec2(0.0, 90.0))
            .show(ui.ctx(), |ui| {
                ui.set_min_width(460.0);
                ui.label(label);
                let filter = ui.add_enabled(
                    !busy,
                    egui::TextEdit::singleline(&mut dialog.filter)
                        .hint_text(if dialog.request.kind.lists_destinations() {
                            tr!("move_filter")
                        } else {
                            tr!("move_class_hint")
                        })
                        .desired_width(f32::INFINITY),
                );
                if !dialog.opened {
                    dialog.opened = true;
                    filter.request_focus();
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        if dialog.loading.is_some() || dialog.search.is_some() {
                            ui.spinner();
                        }
                        for &i in &shown {
                            let Some(place) = dialog.destinations.get(i) else {
                                continue;
                            };
                            let chosen = dialog.selected == Some(i);
                            let row = ui.horizontal(|ui| {
                                let pick = ui.selectable_label(chosen, place.label.as_str());
                                if !place.detail.is_empty() {
                                    ui.label(
                                        RichText::new(&place.detail)
                                            .small()
                                            .color(t.text_secondary),
                                    );
                                }
                                pick
                            });
                            let pick = row.inner;
                            if chosen && step != 0 {
                                pick.scroll_to_me(None);
                            }
                            if pick.clicked() {
                                dialog.selected = Some(i);
                            }
                            if pick.double_clicked() {
                                dialog.selected = Some(i);
                                submit = !busy;
                            }
                        }
                    });
                if dialog.request.kind == MoveKind::Resource {
                    ui.add_space(4.0);
                    ui.add_enabled(
                        !busy,
                        egui::Checkbox::new(
                            &mut dialog.update_references,
                            tr!("move_update_references"),
                        ),
                    );
                }
                if let Some(error) = &dialog.error {
                    ui.label(RichText::new(error).small().color(t.error));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if busy {
                        ui.spinner();
                    }
                    if ui
                        .add_enabled(
                            !busy && dialog.chosen().is_some(),
                            egui::Button::new(tr!("change_signature_refactor")),
                        )
                        .clicked()
                    {
                        submit = true;
                    }
                    if ui.button(tr!("cancel")).clicked() {
                        cancel = true;
                    }
                });
            });
        if cancel {
            self.close_move_dialog(ui);
        } else if submit && let Some(dialog) = &mut self.intel.moving.dialog {
            dialog.submit();
            if dialog.running.is_some() {
                self.assist.refactoring = Some(tr!("refactor_move").into());
            }
        }
    }
}
