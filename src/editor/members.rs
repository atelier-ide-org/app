//! Override Methods (Ctrl+O) and Implement Methods (Ctrl+I), as in IntelliJ IDEA.
//!
//! In Java, jdtls lists the methods of the supertypes of the class at the caret: the IDE shows
//! them in a dialog, the ones checked are written by jdtls where the caret is. In Rust and in
//! TypeScript and JavaScript, the server only offers a code action that writes them all: it is
//! applied at once, or chosen in a list when there are several (a class with two interfaces).
//! See [`crate::languages::lsp::members`]. tsserver has no action that overrides methods: Ctrl+O
//! in TypeScript and JavaScript reads the base classes itself, see
//! [`crate::languages::javascript::overrides`].

use super::{
    EditorState, Options,
    assist::{Choice, Chooser, Entry},
};
use crate::languages::{
    Location, Oneshot, TextEdit,
    javascript::{
        analysis::{Dialect, use_dialect},
        navigate,
        overrides::{self, ClassDecl, Member, StubStyle},
    },
    lsp::{
        Client,
        extras::Refactoring,
        from_position,
        members::{self, Members, Method},
    },
};
use eframe::egui::{self, Align2, Key, RichText, Ui, vec2};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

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
    /// Override Methods in TypeScript and JavaScript: where the base class is declared.
    Script(Box<ScriptStart>),
}

/// A class and its members, the bases of a class the closest first.
type Level = (String, Vec<Member>);

/// Override Methods in TypeScript and JavaScript, waiting for the language service to tell
/// where the base class is declared.
pub(super) struct ScriptStart {
    text: String,
    path: Option<PathBuf>,
    language: String,
    /// The `class` keyword of the subclass.
    class_start: usize,
    own: Vec<Member>,
    chain: Vec<Level>,
    style: StubStyle,
    answer: Oneshot<Vec<Location>>,
}

/// Who writes the methods checked.
enum Target {
    /// jdtls, given back the `CodeActionParams` of the caret.
    Java { client: Arc<Client>, context: Value },
    /// The IDE, the stubs of these members (in the order of the list) into the class at the caret.
    Script {
        members: Vec<Member>,
        style: StubStyle,
    },
}

/// The methods of the supertypes, to check the ones to write.
pub(super) struct Dialog {
    kind: Members,
    target: Target,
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
    fn new(kind: Members, target: Target, methods: Vec<Method>) -> Self {
        let checked = initial_checks(kind, methods.len());
        Self {
            kind,
            target,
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
        if kind == Members::Override && matches!(opt.language, "js" | "ts" | "jsx" | "tsx") {
            self.script_overrides_start(text, opt);
            return;
        }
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
                            self.intel.members_dialog = Some(Box::new(Dialog::new(
                                kind,
                                Target::Java { client, context },
                                methods,
                            )));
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
                Start::Script(start) => match start.answer.take() {
                    None => {
                        self.intel.members_start = Some(Start::Script(start));
                        wait();
                    }
                    Some(locations) => self.script_overrides_found(*start, &locations),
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
    pub(super) fn members_paint(&mut self, ui: &Ui, text: &str, opt: &Options) {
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
                match &dialog.target {
                    Target::Java { client, context } => {
                        dialog.error = None;
                        dialog.adding = Some(members::java_add(
                            client,
                            context.clone(),
                            &methods,
                            title(dialog.kind).trim_end_matches('…'),
                        ));
                    }
                    Target::Script { members, style } => {
                        let picked: Vec<&Member> = members
                            .iter()
                            .zip(&dialog.checked)
                            .filter(|(_, c)| **c)
                            .map(|(m, _)| m)
                            .collect();
                        let edit = script_stubs(text, self.cursor, &picked, *style);
                        self.assist.apply = edit.map(|e| vec![e]);
                        self.close_members_dialog(ui);
                    }
                }
            }
        }
    }

    /// Ctrl+O in TypeScript and JavaScript: the bases of the class at the caret, as the file and
    /// its imports tell; the language service is asked where the base is when they do not.
    fn script_overrides_start(&mut self, text: &str, opt: &Options) {
        let Some(assist) = &opt.assist else { return };
        let Some(class) = overrides::class_at(text, self.cursor) else {
            self.assist.message = Some(nothing(Members::Override).into());
            return;
        };
        if class.base.is_none() {
            self.assist.message = Some(nothing(Members::Override).into());
            return;
        }
        let path = assist.doc.path.clone();
        let language = assist.doc.language.clone();
        let typed = Dialect::of(path.as_deref(), &language).is_ts() || language == "tsx";
        let style = StubStyle {
            typed,
            override_keyword: typed && no_implicit_override(path.as_deref()),
        };
        let own = overrides::members(text, &class);
        let mut chain = Vec::new();
        match follow(text, path.as_deref(), &language, &class, &mut chain) {
            Some(at) if chain.is_empty() => {
                self.intel.members_start = Some(Start::Script(Box::new(ScriptStart {
                    answer: assist.service.definition(&assist.doc, text, at),
                    text: text.to_string(),
                    path,
                    language,
                    class_start: class.start,
                    own,
                    chain,
                    style,
                })));
            }
            _ => self.script_overrides_open(own, chain, style),
        }
    }

    /// The language service told where the base class is declared.
    fn script_overrides_found(&mut self, start: ScriptStart, locations: &[Location]) {
        let ScriptStart {
            text,
            path,
            language,
            class_start,
            own,
            mut chain,
            style,
            ..
        } = start;
        for location in locations {
            let (text, path) = match &location.path {
                Some(file) => match read_source(file) {
                    Some(source) => (source, Some(file.clone())),
                    None => continue,
                },
                None => (text.clone(), path.clone()),
            };
            let offset = from_position(&text, location.line, location.column);
            let Some(base) = overrides::class_at(&text, offset)
                .filter(|c| location.path.is_some() || c.start != class_start)
            else {
                continue;
            };
            chain.push(level(&text, &base));
            follow(&text, path.as_deref(), &language, &base, &mut chain);
            break;
        }
        self.script_overrides_open(own, chain, style);
    }

    /// The dialog of the members of the bases the class may override.
    fn script_overrides_open(&mut self, own: Vec<Member>, chain: Vec<Level>, style: StubStyle) {
        if chain.is_empty() {
            self.assist.message = Some(tr!("members_base_not_found").into());
            return;
        }
        let found = overrides::overridable_members(&own, &chain);
        if found.is_empty() {
            self.assist.message = Some(nothing(Members::Override).into());
            return;
        }
        let methods = found
            .iter()
            .map(|(class, m)| Method {
                name: overrides::display_name(m),
                parameters: overrides::param_list(m, style.typed),
                declaring: class.clone(),
                unimplemented: m.is_abstract,
                raw: Value::Null,
            })
            .collect();
        let target = Target::Script {
            members: found.into_iter().map(|(_, m)| m).collect(),
            style,
        };
        self.assist.popup = None;
        self.assist.chooser = None;
        self.intel.members_dialog = Some(Box::new(Dialog::new(Members::Override, target, methods)));
    }
}

/// The bases a chain follows at most (a loop of imports ends there).
const MAX_BASES: usize = 16;

/// A source file the IDE reads to find a base class, not a huge one: its open document's text
/// when it is open.
fn read_source(path: &Path) -> Option<String> {
    crate::languages::open_texts::read(path).filter(|t| t.len() <= 4_000_000)
}

fn level(text: &str, class: &ClassDecl) -> Level {
    (
        class.name.clone().unwrap_or_else(|| "class".into()),
        overrides::members(text, class),
    )
}

/// Follows the bases of `class` (in `text`, of the file `path`) as far as the files and their
/// relative imports tell, adding them to `chain`. The base of `class` itself, when they do not
/// tell where it is: where its name is written, to ask the language service.
fn follow(
    text: &str,
    path: Option<&Path>,
    language: &str,
    class: &ClassDecl,
    chain: &mut Vec<Level>,
) -> Option<usize> {
    let mut source = (text.to_string(), path.map(Path::to_path_buf));
    let mut class = class.clone();
    for depth in 0..MAX_BASES {
        let (name, at) = class.base.clone()?;
        let (text, path) = &source;
        if let Some(base) = overrides::find_class(text, &name).filter(|b| b.start != class.start) {
            chain.push(level(text, &base));
            class = base;
            continue;
        }
        let found = {
            let _dialect = use_dialect(Dialect::of(path.as_deref(), language));
            navigate::definition(text, at, path.as_deref())
        };
        let elsewhere = found.into_iter().find_map(|l| {
            let file = l.path.clone()?;
            let source = read_source(&file)?;
            let base = overrides::class_at(&source, from_position(&source, l.line, l.column))?;
            Some((source, file, base))
        });
        match elsewhere {
            Some((text, file, base)) => {
                chain.push(level(&text, &base));
                source = (text, Some(file));
                class = base;
            }
            None => return (depth == 0).then_some(at),
        }
    }
    None
}

/// The stubs of `picked` written in the class at the caret.
fn script_stubs(
    text: &str,
    cursor: usize,
    picked: &[&Member],
    style: StubStyle,
) -> Option<TextEdit> {
    let class = overrides::class_at(text, cursor)?;
    let own = overrides::members(text, &class);
    let unit = overrides::indent_unit(text);
    let stubs: Vec<Vec<String>> = picked
        .iter()
        .map(|m| overrides::stub(m, style, &unit))
        .collect();
    let (range, new_text) = overrides::insertion(text, &class, &own, cursor, &stubs, &unit);
    Some(TextEdit { range, new_text })
}

/// Whether the closest `tsconfig.json` above the file, or one it extends, sets
/// `noImplicitOverride`: then `override` is written.
fn no_implicit_override(path: Option<&Path>) -> bool {
    let Some(dir) = path.and_then(Path::parent) else {
        return false;
    };
    dir.ancestors()
        .map(|d| d.join("tsconfig.json"))
        .find(|p| p.is_file())
        .and_then(|config| config_flag(&config, 0))
        .unwrap_or(false)
}

fn config_flag(config: &Path, depth: usize) -> Option<bool> {
    let text = std::fs::read_to_string(config).ok()?;
    let (flag, extends) = overrides::tsconfig_settings(&text);
    if flag.is_some() || depth >= 5 {
        return flag;
    }
    let dir = config.parent()?;
    extends
        .iter()
        .rev()
        .filter(|e| e.starts_with('.'))
        .find_map(|e| {
            let name = if e.ends_with(".json") {
                e.clone()
            } else {
                format!("{e}.json")
            };
            config_flag(&dir.join(name), depth + 1)
        })
}

#[cfg(test)]
#[path = "../../test/editor/members/tests.rs"]
mod tests;
