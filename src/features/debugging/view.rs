//! The Debug tool window: the frames and the variables of the stopped program, its output, and
//! the buttons that step through it.

use super::{
    model::{Output, Scope, State, Stop, Stream, Variable, Watched},
    session::Session,
};
use crate::{theme::Theme, ui};
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Key, Layout, Margin, RichText, Sense, TextEdit,
    Ui, pos2,
    text::{LayoutJob, TextWrapping},
    vec2,
};
use regex::Regex;
use std::{collections::HashSet, sync::LazyLock};

const LINE_HEIGHT: f32 = 18.0;
/// A longer line of the output goes on on the next one.
const MAX_LINE: usize = 2000;
/// How much of a value a row of the tree lays out, and how much its tooltip shows.
const MAX_VALUE: usize = 400;
const MAX_TOOLTIP: usize = 4000;
/// The expressions the input line remembers.
const HISTORY: usize = 50;

pub enum Action {
    Rerun,
    Stop,
    Resume,
    Pause,
    StepOver,
    StepInto,
    StepOut,
    SelectThread(i64),
    /// The index of a frame of the selected thread.
    SelectFrame(usize),
    /// An expression typed in the console.
    Evaluate(String),
    AddWatch(String),
    /// A watch (its index) changed; emptied, it goes.
    EditWatch(usize, String),
    RemoveWatch(usize),
    /// A variable (its name, in the container `reference`) is given a new value.
    SetVariable {
        reference: i64,
        name: String,
        value: String,
    },
    /// Opens the Breakpoints dialog.
    Breakpoints,
    /// Mute Breakpoints turned on or off.
    Mute(bool),
}

/// The first name of the key of a watch: no scope is named so.
const WATCHES: &str = "\u{1}watches";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Scope,
    Variable,
    /// A watch, by its index.
    Watch(usize),
    /// Stands for the children of a node until the adapter gave them.
    Loading,
}

/// A row of the tree of the variables.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The names from the scope down to this node.
    pub key: Vec<String>,
    pub depth: usize,
    pub kind: Kind,
    pub name: String,
    pub value: String,
    /// The type of the variable.
    pub of: Option<String>,
    /// None for a node that has no children.
    pub open: Option<bool>,
    /// The scope or the variable that holds a variable (what `setVariable` takes); 0 else.
    pub parent: i64,
    /// The expression that gives it, for Add to Watches.
    pub expression: Option<String>,
    /// The value is why a watch could not be evaluated.
    pub error: bool,
}

impl Row {
    fn new(key: Vec<String>, depth: usize, kind: Kind, name: String) -> Self {
        Self {
            key,
            depth,
            kind,
            name,
            value: String::new(),
            of: None,
            open: None,
            parent: 0,
            expression: None,
            error: false,
        }
    }
}

/// The rows of the watches, at the top of the tree: each with its value, or why it has none,
/// and what is under it when it is open. `values` are the watches with their value, none
/// while it is waited for (or while the program runs).
pub fn watch_rows(
    values: &[(String, Option<Watched>)],
    toggled: &HashSet<Vec<String>>,
    children: &mut dyn FnMut(i64) -> Option<Vec<Variable>>,
) -> Vec<Row> {
    let mut out = Vec::new();
    for (index, (expression, value)) in values.iter().enumerate() {
        let key = vec![WATCHES.to_string(), index.to_string(), expression.clone()];
        let mut row = Row::new(key.clone(), 0, Kind::Watch(index), expression.clone());
        let mut reference = 0;
        match value {
            Some(Ok(variable)) => {
                row.value = variable.value.clone();
                row.of = variable.kind.clone();
                reference = variable.reference;
                row.open = (reference != 0).then(|| toggled.contains(&key));
            }
            Some(Err(error)) => {
                row.value = error.clone();
                row.error = true;
            }
            None => {}
        }
        row.expression = Some(expression.clone());
        let open = row.open == Some(true);
        out.push(row);
        if open {
            under(&key, reference, toggled, children, &mut out);
        }
    }
    out
}

/// The rows of the tree: the scopes, and what is under each open node. The first scope that is
/// not expensive is open and everything else closed, unless `toggled` names the node.
/// `children` gives the variables of a reference, none while they are waited for.
pub fn rows(
    scopes: &[Scope],
    toggled: &HashSet<Vec<String>>,
    children: &mut dyn FnMut(i64) -> Option<Vec<Variable>>,
) -> Vec<Row> {
    let mut out = Vec::new();
    let first = scopes.iter().position(|s| !s.expensive);
    for (index, scope) in scopes.iter().enumerate() {
        let key = vec![scope.name.clone()];
        let open = (first == Some(index)) != toggled.contains(&key);
        let mut row = Row::new(key.clone(), 0, Kind::Scope, scope.name.clone());
        row.open = Some(open);
        out.push(row);
        if open {
            under(&key, scope.reference, toggled, children, &mut out);
        }
    }
    out
}

fn under(
    parent: &[String],
    reference: i64,
    toggled: &HashSet<Vec<String>>,
    children: &mut dyn FnMut(i64) -> Option<Vec<Variable>>,
    out: &mut Vec<Row>,
) {
    // A watch has two more names in its key than its depth: the mark and its index.
    let depth = match parent.first().map(String::as_str) {
        Some(WATCHES) => parent.len() - 2,
        _ => parent.len(),
    };
    let Some(variables) = children(reference) else {
        out.push(Row::new(
            parent.to_vec(),
            depth,
            Kind::Loading,
            String::new(),
        ));
        return;
    };
    for variable in variables {
        let mut key = parent.to_vec();
        key.push(variable.name.clone());
        let open = (variable.reference != 0).then(|| toggled.contains(&key));
        out.push(Row {
            value: variable.value,
            of: variable.kind,
            open,
            parent: reference,
            expression: variable.expression,
            ..Row::new(key.clone(), depth, Kind::Variable, variable.name)
        });
        if open == Some(true) {
            under(&key, variable.reference, toggled, children, out);
        }
    }
}

/// A line of the console.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub stream: Stream,
    pub text: String,
}

/// What the program and the debugger wrote, cut in lines.
#[derive(Default)]
pub struct Console {
    pub lines: Vec<Line>,
    /// How many pieces of the output were read.
    taken: usize,
    /// The last line has no end yet: what comes next on its stream goes on it.
    open: bool,
}

/// The colors and cursor moves a program writes for a terminal.
static ESCAPES: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\x1b\[[0-9;?]*[A-Za-z]").expect("escapes"));

impl Console {
    /// Reads what was written since the last call; `output` is everything the session wrote.
    pub fn feed(&mut self, output: &[Output]) {
        if output.len() < self.taken {
            *self = Self::default();
        }
        for piece in &output[self.taken..] {
            self.write(piece.stream, &ESCAPES.replace_all(&piece.text, ""));
        }
        self.taken = output.len();
    }

    /// Empties the console; what was read is not shown again.
    pub fn clear(&mut self) {
        self.lines.clear();
        self.open = false;
    }

    fn write(&mut self, stream: Stream, text: &str) {
        for part in text.split_inclusive('\n') {
            let ended = part.ends_with('\n');
            let mut rest = part.trim_end_matches(['\n', '\r']);
            loop {
                if !self.open || self.lines.last().is_none_or(|l| l.stream != stream) {
                    let text = String::new();
                    self.lines.push(Line { stream, text });
                }
                let line = self.lines.last_mut().expect("a line");
                let mut room = MAX_LINE.saturating_sub(line.text.len()).min(rest.len());
                while !rest.is_char_boundary(room) {
                    room -= 1;
                }
                line.text.push_str(&rest[..room]);
                rest = &rest[room..];
                // Full, or no room left for the next character.
                self.open = line.text.len() < MAX_LINE && rest.is_empty();
                if rest.is_empty() {
                    break;
                }
            }
            if ended {
                self.open = false;
            }
        }
    }
}

/// What the status of the window says, and whether it is an error.
pub fn status(
    state: &State,
    stop: Option<&Stop>,
    error: Option<&str>,
    code: Option<i64>,
) -> (String, bool) {
    match state {
        State::Starting(message) => (one_line(message), false),
        State::Running => (tr!("debugging.running").into(), false),
        State::Stopped => {
            let reason = stop.map_or("", |s| s.reason.as_str());
            let text = match reason {
                "breakpoint" => tr!("debugging.stopped_breakpoint").into(),
                "step" => tr!("debugging.stopped_step").into(),
                "pause" => tr!("debugging.stopped_pause").into(),
                "exception" => tr!("debugging.stopped_exception").into(),
                "entry" => tr!("debugging.stopped_entry").into(),
                "" => tr!("debugging.stopped").into(),
                other => trf!("debugging.stopped_other", reason = other),
            };
            let description = stop
                .and_then(|s| s.description.as_deref())
                .map(one_line)
                .filter(|d| !d.is_empty());
            match description {
                Some(description) => (format!("{text}{}{description}", tr!("text")), false),
                None => (text, false),
            }
        }
        State::Ended => match (error.filter(|e| !e.is_empty()), code) {
            (Some(error), _) => (one_line(error), true),
            (None, Some(code)) => (trf!("debugging.exit_code", code = code), code != 0),
            (None, None) => (tr!("debugging.ended").into(), false),
        },
    }
}

fn one_line(text: &str) -> String {
    text.trim().replace(['\n', '\r', '\t'], " ")
}

/// The start of a text, at most `max` bytes of it.
fn start(text: &str, max: usize) -> &str {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// `name`, or `fallback` while the icon set has no such icon.
fn icon(name: &'static str, fallback: &'static str) -> &'static str {
    match crate::icon_set::source(name, true) {
        Some(_) => name,
        None => fallback,
    }
}

/// What is being typed in the tree.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Editing {
    /// A new watch, at the top.
    NewWatch(String),
    /// A watch, by its index.
    Watch(usize, String),
    /// The value of the variable of this key.
    Value(Vec<String>, String),
}

#[derive(Default)]
pub struct View {
    /// The nodes of the tree that are not as they are by default (the first scope open, the
    /// rest closed), by the names down to them: so that they stay open after a step.
    toggled: HashSet<Vec<String>>,
    /// The rows of the tree, for this revision of the session.
    rows: Vec<Row>,
    made: Option<u64>,
    /// The watches the rows were made with, and whether a value of one is waited for.
    watches: Vec<String>,
    waiting: bool,
    editing: Option<Editing>,
    console: Console,
    /// The expression being typed.
    input: String,
    history: Vec<String>,
    /// The expression of the history that is shown again.
    recalled: Option<usize>,
    /// The breakpoints are muted: the button of the toolbar is down.
    pub muted: bool,
}

impl View {
    /// A new session: the output starts again, what was open in the tree stays.
    pub fn reset(&mut self) {
        self.rows.clear();
        self.made = None;
        self.editing = None;
        self.console = Console::default();
    }

    /// Draws the window; `watches` are the expressions watched.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        session: Option<&mut Session>,
        watches: &[String],
        again: bool,
    ) -> Option<Action> {
        let mut action = None;
        let Some(session) = session else {
            toolbar(ui, None, (again, self.muted), &mut action);
            ui.add_space(12.0);
            let t = ui::theme(ui.ctx());
            let keys = crate::keymap::shortcut("debug.debug");
            let hint = trf!("debugging.nothing_debugged", keys = keys);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(hint).color(t.text_secondary));
            });
            return action;
        };
        self.console.feed(session.output());
        self.make_rows(session, watches);
        let session: &Session = session;
        toolbar(ui, Some(session), (again, self.muted), &mut action);
        ui.add_space(2.0);
        let width = ui.available_width();
        egui::Panel::left("debugging_frames")
            .default_size((width * 0.22).clamp(180.0, 360.0))
            .size_range(120.0..=900.0)
            .resizable(true)
            .frame(Frame::NONE)
            .show(ui, |ui| frames(ui, session, &mut action));
        egui::Panel::right("debugging_console")
            .default_size((width * 0.4).clamp(240.0, 900.0))
            .size_range(160.0..=1600.0)
            .resizable(true)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(8, 0)))
            .show(ui, |ui| self.console(ui, session, &mut action));
        egui::CentralPanel::default()
            .frame(Frame::NONE)
            .show(ui, |ui| self.variables(ui, session, &mut action));
        action
    }

    /// Makes the rows again when the session or the watches changed, asking the session the
    /// variables of the open nodes and the values of the watches.
    fn make_rows(&mut self, session: &mut Session, watches: &[String]) {
        let loading = self.rows.iter().any(|r| r.kind == Kind::Loading);
        if self.made == Some(session.revision())
            && !loading
            && !self.waiting
            && self.watches == watches
        {
            return;
        }
        let stopped = *session.state() == State::Stopped;
        let values: Vec<(String, Option<Watched>)> = (watches.iter())
            .map(|w| (w.clone(), session.watch(w).cloned()))
            .collect();
        self.waiting = stopped && values.iter().any(|(_, v)| v.is_none());
        let scopes = session.scopes().to_vec();
        let mut children = |reference| session.variables(reference).map(<[Variable]>::to_vec);
        let mut made = watch_rows(&values, &self.toggled, &mut children);
        made.extend(rows(&scopes, &self.toggled, &mut children));
        self.rows = made;
        self.watches = watches.to_vec();
        self.made = Some(session.revision());
    }

    fn variables(&mut self, ui: &mut Ui, session: &Session, action: &mut Option<Action>) {
        let t = ui::theme(ui.ctx());
        let stopped = *session.state() == State::Stopped;
        let settable = stopped && session.supports("supportsSetVariable");
        ui.horizontal(|ui| {
            ui.set_min_height(ui::BUTTON);
            ui.add_space(8.0);
            ui::section(ui, tr!("debugging.variables"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(4.0);
                let tip =
                    crate::keymap::tip(tr!("debugging.view_breakpoints"), "debug.view_breakpoints");
                if ui::icon_button(ui, icon("breakpoint", "debug"), &tip).clicked() {
                    *action = Some(Action::Breakpoints);
                }
                if ui::icon_button(ui, "add", tr!("debugging.new_watch")).clicked() {
                    self.editing = Some(Editing::NewWatch(String::new()));
                }
            });
        });
        if let Some(Editing::NewWatch(text)) = &mut self.editing {
            let (rect, _) = ui::row(ui, false);
            let field = TextEdit::singleline(text)
                .id_salt("debugging_new_watch")
                .hint_text(tr!("debugging.watch_hint"))
                .font(FontId::monospace(12.0));
            let response = ui.put(rect.shrink2(vec2(6.0, 1.0)), field);
            response.request_focus();
            if let Some(done) = typed(ui, &response) {
                if let Some(expression) = done.then(|| text.clone()) {
                    *action = Some(Action::AddWatch(expression));
                }
                self.editing = None;
            }
        }
        if self.rows.is_empty() {
            if !stopped {
                ui.add_space(8.0);
                ui.vertical_centered(|ui| {
                    let text = tr!("debugging.not_stopped");
                    ui.label(RichText::new(text).color(t.text_secondary));
                });
            }
            return;
        }
        let mut toggle = None;
        let mut edit = None;
        egui::ScrollArea::vertical()
            .id_salt("debugging_variables")
            .auto_shrink([false, false])
            .show_rows(ui, ui::ROW, self.rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in &self.rows[range] {
                    let (rect, response) = ui::row(ui, false);
                    let x = rect.left() + 6.0 + row.depth as f32 * 16.0;
                    if let Some(open) = row.open {
                        ui::paint_chevron(ui, pos2(x + 8.0, rect.center().y), open);
                    }
                    let left = x + 20.0;
                    let width = (rect.right() - 8.0 - left).max(10.0);
                    // A watch or a value being typed is a field in the place of the row.
                    let typing = match (&mut self.editing, row.kind) {
                        (Some(Editing::Watch(at, text)), Kind::Watch(index)) if *at == index => {
                            Some((text, false))
                        }
                        (Some(Editing::Value(key, text)), Kind::Variable) if *key == row.key => {
                            Some((text, true))
                        }
                        _ => None,
                    };
                    if let Some((text, value)) = typing {
                        let mut field_rect = rect;
                        field_rect.min.x = left;
                        if value {
                            let name = format!("{} =", row.name);
                            let font = FontId::proportional(12.5);
                            let painter = ui.painter();
                            let at = pos2(left, rect.center().y);
                            let drawn = painter.text(at, Align2::LEFT_CENTER, name, font, t.link);
                            field_rect.min.x = drawn.right() + 6.0;
                        }
                        let field = TextEdit::singleline(text)
                            .id_salt(("debugging_edit", &row.key))
                            .font(FontId::monospace(12.0));
                        let response = ui.put(field_rect.shrink2(vec2(2.0, 1.0)), field);
                        response.request_focus();
                        if let Some(done) = typed(ui, &response) {
                            edit = Some(done.then(|| match row.kind {
                                Kind::Watch(index) => Action::EditWatch(index, text.clone()),
                                _ => Action::SetVariable {
                                    reference: row.parent,
                                    name: row.name.clone(),
                                    value: text.clone(),
                                },
                            }));
                        }
                        continue;
                    }
                    let galley = ui.painter().layout_job(job(row, &t, width));
                    let cut = galley.elided || row.value.len() > MAX_VALUE;
                    let at = pos2(left, rect.center().y - galley.size().y / 2.0);
                    ui.painter().galley(at, galley, t.text);
                    if row.kind == Kind::Loading {
                        continue;
                    }
                    let response = match cut {
                        true => response.on_hover_text(tooltip(row)),
                        false => response,
                    };
                    if response.clicked() && row.open.is_some() {
                        toggle = Some(row.key.clone());
                    }
                    let set_value = || Editing::Value(row.key.clone(), row.value.clone());
                    if response.double_clicked() {
                        match row.kind {
                            Kind::Watch(index) => {
                                self.editing = Some(Editing::Watch(index, row.name.clone()));
                            }
                            Kind::Variable if settable => self.editing = Some(set_value()),
                            _ => {}
                        }
                    }
                    response.context_menu(|ui| {
                        ui::menu_begin(ui);
                        if let Kind::Watch(index) = row.kind {
                            if ui::menu_item(ui, None, tr!("debugging.edit_watch"), None, false)
                                .clicked()
                            {
                                self.editing = Some(Editing::Watch(index, row.name.clone()));
                                ui.close();
                            }
                            if ui::menu_item(
                                ui,
                                Some("delete"),
                                tr!("debugging.remove_watch"),
                                None,
                                false,
                            )
                            .clicked()
                            {
                                *action = Some(Action::RemoveWatch(index));
                                ui.close();
                            }
                            ui::menu_separator(ui);
                        }
                        if row.kind == Kind::Variable {
                            if settable
                                && ui::menu_item(ui, None, tr!("debugging.set_value"), None, false)
                                    .clicked()
                            {
                                self.editing = Some(set_value());
                                ui.close();
                            }
                            if ui::menu_item(ui, None, tr!("debugging.add_to_watches"), None, false)
                                .clicked()
                            {
                                let expression = row.expression.clone();
                                *action = Some(Action::AddWatch(
                                    expression.unwrap_or_else(|| row.name.clone()),
                                ));
                                ui.close();
                            }
                        }
                        if matches!(row.kind, Kind::Variable | Kind::Watch(_))
                            && ui::menu_item(
                                ui,
                                Some("copy"),
                                tr!("debugging.copy_value"),
                                None,
                                false,
                            )
                            .clicked()
                        {
                            ui.ctx().copy_text(row.value.clone());
                            ui.close();
                        }
                        if ui::menu_item(ui, None, tr!("debugging.copy_name"), None, false)
                            .clicked()
                        {
                            ui.ctx().copy_text(row.name.clone());
                            ui.close();
                        }
                    });
                }
            });
        if let Some(done) = edit {
            if done.is_some() {
                *action = done;
            }
            self.editing = None;
        }
        if let Some(key) = toggle {
            if !self.toggled.remove(&key) {
                self.toggled.insert(key);
            }
            self.made = None;
        }
    }

    fn console(&mut self, ui: &mut Ui, session: &Session, action: &mut Option<Action>) {
        let t = ui::theme(ui.ctx());
        let mut clear = false;
        ui.horizontal(|ui| {
            ui.set_min_height(ui::BUTTON);
            ui::section(ui, tr!("debugging.console"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                clear |= ui::icon_button(ui, "delete", tr!("debugging.clear")).clicked();
            });
        });
        let lines = &self.console.lines;
        let font = FontId::monospace(12.5);
        let height = (ui.available_height() - 30.0).max(LINE_HEIGHT);
        egui::ScrollArea::both()
            .id_salt("debugging_console_lines")
            .auto_shrink([false, false])
            .max_height(height)
            .stick_to_bottom(true)
            .show_rows(ui, LINE_HEIGHT, lines.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for line in &lines[range] {
                    let color = match line.stream {
                        Stream::Stdout => t.text,
                        Stream::Stderr => t.error,
                        Stream::Console => t.text_secondary,
                    };
                    let mut job =
                        LayoutJob::simple_singleline(line.text.clone(), font.clone(), color);
                    job.wrap.max_width = f32::INFINITY;
                    ui.horizontal(|ui| {
                        ui.set_min_height(LINE_HEIGHT);
                        let galley = ui.painter().layout_job(job);
                        let response = ui.add(egui::Label::new(galley).sense(Sense::click()));
                        response.context_menu(|ui| {
                            ui::menu_begin(ui);
                            let copy = tr!("debugging.copy_line");
                            if ui::menu_item(ui, Some("copy"), copy, None, false).clicked() {
                                ui.ctx().copy_text(line.text.clone());
                                ui.close();
                            }
                            if ui::menu_item(ui, None, tr!("debugging.copy_all"), None, false)
                                .clicked()
                            {
                                let all: Vec<&str> =
                                    lines.iter().map(|l| l.text.as_str()).collect();
                                ui.ctx().copy_text(all.join("\n"));
                                ui.close();
                            }
                            if ui::menu_item(ui, None, tr!("debugging.clear"), None, false)
                                .clicked()
                            {
                                clear = true;
                                ui.close();
                            }
                        });
                    });
                }
            });
        if clear {
            self.console.clear();
        }
        ui.add_space(2.0);
        let stopped = *session.state() == State::Stopped;
        let field = ui.add_enabled(
            stopped,
            egui::TextEdit::singleline(&mut self.input)
                .id_salt("debugging_input")
                .hint_text(tr!("debugging.evaluate_hint"))
                .font(font)
                .desired_width(f32::INFINITY),
        );
        if field.has_focus() {
            let (up, down) =
                ui.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown)));
            if up || down {
                self.recall(up);
            }
        }
        if field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            if let Some(expression) = self.entered() {
                *action = Some(Action::Evaluate(expression));
            }
            field.request_focus();
        }
    }

    /// Takes the expression typed, when there is one, and remembers it.
    fn entered(&mut self) -> Option<String> {
        let expression = std::mem::take(&mut self.input).trim().to_string();
        self.recalled = None;
        if expression.is_empty() {
            return None;
        }
        self.history.retain(|h| *h != expression);
        self.history.push(expression.clone());
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
        Some(expression)
    }

    /// Shows the expression typed before the one shown (`older`), or the one after it.
    fn recall(&mut self, older: bool) {
        let at = match (self.recalled, older) {
            (None, true) => self.history.len().checked_sub(1),
            (Some(at), true) => Some(at.saturating_sub(1)),
            (Some(at), false) => Some(at + 1).filter(|&next| next < self.history.len()),
            (None, false) => return,
        };
        self.recalled = at;
        self.input = at.map(|at| self.history[at].clone()).unwrap_or_default();
    }
}

/// Whether a field being typed in is done: Some(true) with Enter, Some(false) with Escape or a
/// click elsewhere.
fn typed(ui: &Ui, response: &egui::Response) -> Option<bool> {
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        return Some(false);
    }
    if response.lost_focus() {
        return Some(ui.input(|i| i.key_pressed(Key::Enter)));
    }
    None
}

/// The title of a panel, as high as the one of the console, which has a button.
fn header(ui: &mut Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.set_min_height(ui::BUTTON);
        ui.add_space(8.0);
        ui::section(ui, text);
    });
}

/// `again`: there is a session to rerun; `muted`: the breakpoints are muted.
fn toolbar(
    ui: &mut Ui,
    session: Option<&Session>,
    (again, muted): (bool, bool),
    action: &mut Option<Action>,
) {
    let t = ui::theme(ui.ctx());
    let state = session.map(Session::state);
    let live = state.is_some_and(|s| *s != State::Ended);
    let running = state == Some(&State::Running);
    let stopped = state == Some(&State::Stopped);
    // The name, and the shortcut of its action of the keymap.
    let tip = |key: &'static str, action: &str| crate::keymap::tip(crate::i18n::t(key), action);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ui::icon_button_enabled(ui, "rerun", again, tr!("debugging.rerun")).clicked() {
            *action = Some(Action::Rerun);
        }
        let stop = tip("debugging.stop", "run.stop");
        if ui::icon_button_enabled(ui, "stop", live, &stop).clicked() {
            *action = Some(Action::Stop);
        }
        if running {
            if pause_button(ui, tr!("debugging.pause")).clicked() {
                *action = Some(Action::Pause);
            }
        } else {
            let resume = tip("debugging.resume", "debug.resume");
            if ui::icon_button_enabled(ui, icon("resume", "run"), stopped, &resume).clicked() {
                *action = Some(Action::Resume);
            }
        }
        ui.separator();
        for (name, fallback, key, keys, step) in [
            (
                "stepOver",
                "arrowRight",
                "debugging.step_over",
                "debug.step_over",
                0,
            ),
            (
                "stepInto",
                "down",
                "debugging.step_into",
                "debug.step_into",
                1,
            ),
            ("stepOut", "up", "debugging.step_out", "debug.step_out", 2),
        ] {
            let name = icon(name, fallback);
            if ui::icon_button_enabled(ui, name, stopped, &tip(key, keys)).clicked() {
                *action = Some(match step {
                    0 => Action::StepOver,
                    1 => Action::StepInto,
                    _ => Action::StepOut,
                });
            }
        }
        ui.separator();
        let mute = if muted {
            tr!("debugging.unmute_breakpoints")
        } else {
            tr!("debugging.mute_breakpoints")
        };
        if ui::icon_toggle(ui, "muteBreakpoints", muted, mute).clicked() {
            *action = Some(Action::Mute(!muted));
        }
        let Some(session) = session else {
            return;
        };
        ui.add_space(6.0);
        if matches!(state, Some(State::Starting(_))) {
            ui.add(egui::Spinner::new().size(12.0));
        }
        let title = RichText::new(session.title()).font(ui::semibold(12.5));
        ui.label(title.color(t.text));
        let (text, bad) = status(
            session.state(),
            session.stop_info(),
            session.error(),
            session.exit_code(),
        );
        let color = if bad { t.error } else { t.text_secondary };
        let width = (ui.available_width() - 8.0).max(10.0);
        let galley = ui::elided(ui, &text, FontId::proportional(12.5), color, width);
        let cut = galley.elided;
        let response = ui.label(galley);
        if cut {
            response.on_hover_text(text);
        }
    });
}

/// The Pause button: its icon, or two bars while the icon set has none.
fn pause_button(ui: &mut Ui, tooltip: &str) -> egui::Response {
    if crate::icon_set::source("pause", true).is_some() {
        return ui::icon_button(ui, "pause", tooltip);
    }
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(ui::BUTTON), Sense::click());
    ui::paint_hover(ui, rect, &response, false);
    let color = ui::theme(ui.ctx()).text_secondary;
    for x in [-3.0, 3.0] {
        let bar = egui::Rect::from_center_size(rect.center() + vec2(x, 0.0), vec2(2.5, 10.0));
        ui.painter().rect_filled(bar, 1.0, color);
    }
    response.on_hover_text(tooltip)
}

/// The frames of the selected thread, under the chooser of the thread when there are several.
fn frames(ui: &mut Ui, session: &Session, action: &mut Option<Action>) {
    let t = ui::theme(ui.ctx());
    header(ui, tr!("debugging.frames"));
    let threads = session.threads();
    if threads.len() > 1 {
        let current = (threads.iter())
            .find(|thread| Some(thread.id) == session.thread())
            .map_or("", |thread| thread.name.as_str());
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            egui::ComboBox::from_id_salt("debugging_thread")
                .selected_text(current)
                .width((ui.available_width() - 16.0).max(60.0))
                .show_ui(ui, |ui| {
                    for thread in threads {
                        let on = Some(thread.id) == session.thread();
                        if ui.selectable_label(on, &thread.name).clicked() && !on {
                            *action = Some(Action::SelectThread(thread.id));
                        }
                    }
                });
        });
        ui.add_space(2.0);
    }
    let all = session.frames();
    let selected = session.frame();
    egui::ScrollArea::vertical()
        .id_salt("debugging_frame_rows")
        .auto_shrink([false, false])
        .show_rows(ui, ui::ROW, all.len(), |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for index in range {
                let frame = &all[index];
                let (rect, response) = ui::row(ui, index == selected);
                let place = frame.path.as_ref().map(|path| {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    format!("{name}:{}", frame.line + 1)
                });
                let mut right = rect.right() - 10.0;
                if let Some(place) = &place {
                    let at = pos2(right, rect.center().y);
                    let font = FontId::proportional(12.0);
                    let color = t.text_secondary;
                    let painter = ui.painter().with_clip_rect(rect);
                    let drawn = painter.text(at, Align2::RIGHT_CENTER, place, font, color);
                    right = drawn.left() - 8.0;
                }
                let left = rect.left() + 14.0;
                let color = match frame.path {
                    Some(_) => t.text,
                    None => t.text_disabled,
                };
                let width = (right - left).max(10.0);
                let font = FontId::proportional(12.5);
                let name = ui::elided(ui, &one_line(&frame.name), font, color, width);
                let at = pos2(left, rect.center().y - name.size().y / 2.0);
                ui.painter().galley(at, name, color);
                if response.clicked() {
                    *action = Some(Action::SelectFrame(index));
                }
                response.on_hover_text(match &frame.path {
                    Some(path) => format!("{}\n{}:{}", frame.name, path.display(), frame.line + 1),
                    None => format!("{}\n{}", frame.name, tr!("debugging.no_source")),
                });
            }
        });
}

/// A row of the tree on one line: the name, the type and the value, each in its color.
fn job(row: &Row, t: &Theme, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    let format = |font: FontId, color: Color32| egui::TextFormat::simple(font, color);
    let plain = FontId::proportional(12.5);
    match row.kind {
        Kind::Loading => {
            let text = tr!("debugging.loading");
            job.append(text, 0.0, format(plain, t.text_disabled));
        }
        Kind::Scope => job.append(&row.name, 0.0, format(ui::semibold(12.5), t.text)),
        Kind::Variable | Kind::Watch(_) => {
            let name = match row.kind {
                Kind::Watch(_) => t.text,
                _ => t.link,
            };
            job.append(&row.name, 0.0, format(plain.clone(), name));
            if let Some(of) = row.of.as_deref().filter(|of| !of.is_empty()) {
                let of = format!("{{{}}}", start(&one_line(of), MAX_VALUE));
                job.append(&of, 6.0, format(plain.clone(), t.text_disabled));
            }
            if !row.value.is_empty() {
                job.append("=", 6.0, format(plain, t.text_secondary));
                let value = one_line(start(&row.value, MAX_VALUE));
                let color = if row.error { t.error } else { t.text };
                job.append(&value, 6.0, format(FontId::monospace(12.0), color));
            }
        }
    }
    job.wrap = TextWrapping {
        max_width: width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    job
}

/// The whole of a row whose text is cut, shown under the mouse.
fn tooltip(row: &Row) -> String {
    let value = start(&row.value, MAX_TOOLTIP);
    let more = if value.len() < row.value.len() {
        "…"
    } else {
        ""
    };
    match row.of.as_deref().filter(|of| !of.is_empty()) {
        Some(of) if row.kind == Kind::Variable => format!("{}: {of}\n{value}{more}", row.name),
        _ if row.value.is_empty() => row.name.clone(),
        _ => format!("{}\n{value}{more}", row.name),
    }
}

#[cfg(test)]
#[path = "../../../test/features/debugging/view_tests.rs"]
mod tests;
