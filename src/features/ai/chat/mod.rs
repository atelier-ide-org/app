//! The AI Assistant tool window: a chat with a model of any of the providers set up in Settings >
//! Tools > AI Assistant, the provider and model chosen per conversation. The answers stream in
//! and render as Markdown; their code blocks can be copied, inserted at the caret, put in place
//! of the selection, applied to the file after a diff, or made a new file. The context attached
//! to a message shows as chips: the current file, the selection, files added with `@`, the
//! problems of the file. The conversations are kept per project and restored at start.
//!
//! The AI actions of the editor (its menu, Find Action, the keymap) open the chat with a prompt
//! made for the selection or the function at the caret: Explain code, Find problems,
//! Refactor/improve, Write documentation, Generate tests, Fix with AI (also an Alt+Enter fix on a
//! problem) and Translate. The Commit window writes its message with [`commit`].
//!
//! Nothing is sent to a provider but on an action of the user.

pub mod commit;
pub mod markdown;
pub mod prompt;
pub mod session;
pub mod store;

use crate::{
    features::ai::{self, ProviderConfig, Role, Use},
    plugins::builtin::{BuiltinPlugin, Command, Dock, Host, ToolWindow},
    ui,
};
use eframe::egui::{self, RichText};
use egui_commonmark::{CommonMarkCache, CommonMarkViewer};
use markdown::Segment;
use prompt::{Action, Attachment, AttachmentKind};
use session::Session;
use std::{
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// The id of the plugin, for its commands (the editor menu runs them).
pub const PLUGIN: &str = "ai_assistant";

/// The command that shows the window and puts the caret in its field.
pub const OPEN: &str = "ai.open";

/// IntelliJ's AI Assistant has no shortcut: the user can give it one in Settings > Keymap.
pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "ai.chat",
    title: crate::i18n::Text("ai_chat.ai_assistant"),
    icon: "aiAssistant",
    dock: Dock::Right,
    shortcut: "",
}];

/// How long the providers set up and the problems of the file are kept before being asked again.
const REFRESH: Duration = Duration::from_secs(2);

/// The languages Translate offers first.
const LANGUAGES: [&str; 14] = [
    "Rust",
    "Python",
    "TypeScript",
    "JavaScript",
    "Java",
    "Kotlin",
    "Go",
    "C#",
    "C++",
    "C",
    "Swift",
    "Ruby",
    "PHP",
    "Dart",
];

struct Providers {
    at: Instant,
    list: Vec<ProviderConfig>,
    chat: Option<(ProviderConfig, String)>,
}

#[derive(Default)]
struct Picker {
    query: String,
    selected: usize,
}

/// Translate waits for the language to translate to.
struct Translate {
    code: prompt::Code,
    language: String,
    config: ProviderConfig,
    model: String,
}

struct NewFile {
    name: String,
    code: String,
    error: Option<String>,
}

/// A code block shown as a diff, waiting to be applied.
struct Apply {
    path: PathBuf,
    /// The text of the file the diff was made from: applied only to it.
    before: String,
    range: Range<usize>,
    code: String,
}

/// A button of a code block: its icon, its label and the action it makes from the block's
/// language and code.
type BlockButton = (
    &'static str,
    &'static str,
    fn(String, String) -> BlockAction,
);

/// A button of a code block.
enum BlockAction {
    Copy(String),
    Insert(String),
    Replace(String),
    Diff(String),
    NewFile(String, String),
}

#[derive(Clone, Copy)]
enum TurnAction {
    Edit,
    Regenerate,
}

#[derive(Default)]
pub struct ChatPlugin {
    root: Option<PathBuf>,
    session: Session,
    markdown: CommonMarkCache,
    input: String,
    focus_input: bool,
    /// The chips turned off: the current file, the selection.
    skip_file: bool,
    skip_selection: bool,
    attach_problems: bool,
    /// Files added with `@`.
    files: Vec<PathBuf>,
    picker: Option<Picker>,
    translate: Option<Translate>,
    rename: Option<(u64, String)>,
    new_file: Option<NewFile>,
    apply: Option<Apply>,
    providers: Option<Providers>,
    /// The provider and model chosen before the conversation they are for exists.
    choice: Option<(String, String)>,
    /// The problems of the active file: when counted, for which file, how many.
    problems: Option<(Instant, Option<PathBuf>, usize)>,
}

fn project_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

/// `code` with the line ends of `text`.
fn same_line_ends(text: &str, code: &str) -> String {
    match text.contains("\r\n") {
        true => code.replace("\r\n", "\n").replace('\n', "\r\n"),
        false => code.to_string(),
    }
}

/// `1 234` for a count of tokens.
fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push('\u{202F}');
        }
        out.push(c);
    }
    out
}

impl ChatPlugin {
    fn file(&self) -> Option<PathBuf> {
        let root = self.root.as_ref()?;
        Some(store::Store::file(&crate::cli::data_dir(), root))
    }

    fn save(&self) {
        if let Some(file) = self.file() {
            let _ = self.session.store.save(&file);
        }
    }

    fn providers(&mut self) -> &Providers {
        if self
            .providers
            .as_ref()
            .is_none_or(|p| p.at.elapsed() > REFRESH)
        {
            self.providers = Some(Providers {
                at: Instant::now(),
                list: ai::providers(),
                chat: ai::for_use(Use::Chat),
            });
        }
        self.providers.as_ref().expect("just set")
    }

    /// The provider and model of the conversation shown, or of the next one.
    fn resolved(&mut self) -> Option<(ProviderConfig, String)> {
        let (provider, model) = match self.session.store.active() {
            Some(c) => (c.provider.clone(), c.model.clone()),
            None => match &self.choice {
                Some((p, m)) => (Some(p.clone()), Some(m.clone())),
                None => (None, None),
            },
        };
        let providers = self.providers();
        session::resolve(
            provider.as_deref(),
            model.as_deref(),
            &providers.list,
            providers.chat.clone(),
        )
    }

    /// The provider and model of the conversation shown, or of the next one; None: those of
    /// Settings.
    fn choose_model(&mut self, choice: Option<(String, String)>) {
        match self.session.store.active_mut() {
            Some(c) => {
                c.provider = choice.as_ref().map(|(p, _)| p.clone());
                c.model = choice.map(|(_, m)| m);
                self.save();
            }
            None => self.choice = choice,
        }
    }

    fn problem_count(&mut self, host: &dyn Host) -> usize {
        let path = host.active_file();
        let fresh = self
            .problems
            .as_ref()
            .is_some_and(|(at, p, _)| at.elapsed() < REFRESH && *p == path);
        if !fresh {
            let n = match &path {
                Some(path) => host.problems().iter().filter(|p| &p.path == path).count(),
                None => 0,
            };
            self.problems = Some((Instant::now(), path, n));
        }
        self.problems.as_ref().map_or(0, |(_, _, n)| *n)
    }

    /// What the chips attach, read now.
    fn attachments(&self, host: &dyn Host) -> Vec<Attachment> {
        let root = host.root().to_path_buf();
        let active = host.active_file();
        let language = host.editor_state().map(|s| s.language).unwrap_or_default();
        let text = host.active_text();
        let mut out = Vec::new();
        let name = |path: &Option<PathBuf>| match path {
            Some(path) => relative(&root, path),
            None => tr!("ai_chat.untitled").to_string(),
        };
        if !self.skip_file
            && let Some(path) = &active
        {
            let content = text
                .as_ref()
                .map(|(t, _)| t.clone())
                .or_else(|| std::fs::read_to_string(path).ok());
            if let Some(content) = content {
                out.push(Attachment {
                    kind: AttachmentKind::File,
                    path: relative(&root, path),
                    language: language.clone(),
                    lines: None,
                    content,
                });
            }
        }
        if !self.skip_selection
            && let Some((text, selection)) = &text
            && selection.end > selection.start
        {
            out.push(Attachment {
                kind: AttachmentKind::Selection,
                path: name(&active),
                language: language.clone(),
                lines: Some(prompt::lines_of(text, selection)),
                content: text[selection.clone()].to_string(),
            });
        }
        if self.attach_problems
            && let Some(path) = &active
        {
            let lines: Vec<String> = host
                .problems()
                .iter()
                .filter(|p| &p.path == path)
                .map(prompt::problem_line)
                .collect();
            if !lines.is_empty() {
                out.push(Attachment {
                    kind: AttachmentKind::Problems,
                    path: relative(&root, path),
                    language: String::new(),
                    lines: None,
                    content: lines.join("\n"),
                });
            }
        }
        for path in &self.files {
            if !self.skip_file && active.as_ref() == Some(path) {
                continue;
            }
            if let Ok(content) = std::fs::read_to_string(path) {
                out.push(Attachment {
                    kind: AttachmentKind::Added,
                    path: relative(&root, path),
                    language: crate::project::language(path).to_string(),
                    lines: None,
                    content,
                });
            }
        }
        out
    }

    fn send(&mut self, host: &mut dyn Host) {
        let text = self.input.trim().to_string();
        if text.is_empty() || self.session.streaming() {
            return;
        }
        let Some((config, model)) = self.resolved() else {
            host.notify(tr!("ai_chat.not_set_up_hint").to_string());
            return;
        };
        if self.session.store.active().is_none() {
            let (provider, model) = match self.choice.take() {
                Some((p, m)) => (Some(p), Some(m)),
                None => (None, None),
            };
            self.session.store.create(provider, model);
        }
        let system = prompt::system_prompt(&project_name(host.root()), &self.attachments(host));
        self.session.send(&text, system, &config, &model);
        self.input.clear();
        self.save();
    }

    fn regenerate(&mut self, host: &mut dyn Host) {
        let Some((config, model)) = self.resolved() else {
            host.notify(tr!("ai_chat.not_set_up_hint").to_string());
            return;
        };
        let system = prompt::system_prompt(&project_name(host.root()), &self.attachments(host));
        if self.session.regenerate(system, &config, &model) {
            self.save();
        }
    }

    fn new_conversation(&mut self) {
        if self
            .session
            .store
            .active()
            .is_some_and(|c| c.turns.is_empty())
        {
            self.focus_input = true;
            return;
        }
        // The next message starts it: an empty conversation is not kept.
        self.session.store.active = None;
        self.choice = None;
        self.input.clear();
        self.focus_input = true;
    }

    /// An AI action on the code of the active editor.
    fn action(&mut self, action: Action, host: &mut dyn Host) {
        host.show_tool_window(&TOOL_WINDOWS[0]);
        let Some((config, model)) = ai::for_use(Use::Actions) else {
            host.notify(tr!("ai_chat.actions_not_set_up").to_string());
            return;
        };
        let Some((text, selection)) = host.active_text() else {
            host.notify(tr!("ai_chat.no_editor").to_string());
            return;
        };
        let language = host.editor_state().map(|s| s.language).unwrap_or_default();
        let path = host.active_file();
        let (range, scope) = prompt::pick(&text, &language, selection);
        let lines = prompt::lines_of(&text, &range);
        let code = prompt::Code {
            path: match &path {
                Some(p) => relative(host.root(), p),
                None => tr!("ai_chat.untitled").to_string(),
            },
            language,
            text: text[range].to_string(),
            lines,
            scope,
        };
        if action == Action::Translate {
            self.translate = Some(Translate {
                code,
                language: String::new(),
                config,
                model,
            });
            return;
        }
        let problems: Vec<String> = match (&path, action) {
            (Some(path), Action::Fix | Action::FindProblems) => host
                .problems()
                .iter()
                .filter(|p| &p.path == path && (lines.0..=lines.1).contains(&(p.line + 1)))
                .map(prompt::problem_line)
                .collect(),
            _ => Vec::new(),
        };
        self.run_action(action, &code, &problems, None, &config, &model, host);
    }

    #[allow(clippy::too_many_arguments)]
    fn run_action(
        &mut self,
        action: Action,
        code: &prompt::Code,
        problems: &[String],
        target: Option<&str>,
        config: &ProviderConfig,
        model: &str,
        host: &mut dyn Host,
    ) {
        self.session.stop();
        self.session
            .store
            .create(Some(config.id.clone()), Some(model.to_string()));
        let message = prompt::action_prompt(action, code, problems, target);
        let system = prompt::system_prompt(&project_name(host.root()), &[]);
        self.session.send(&message, system, config, model);
        let file = code
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&code.path)
            .to_string();
        if let Some(c) = self.session.store.active_mut() {
            c.title = format!("{} · {file}", action.label());
        }
        self.save();
    }

    fn block_action(&mut self, action: BlockAction, ctx: &egui::Context, host: &mut dyn Host) {
        match action {
            BlockAction::Copy(code) => {
                ctx.copy_text(code);
                host.notify(tr!("ai_chat.copied").to_string());
            }
            BlockAction::Insert(code) => {
                let Some((text, selection)) = host.active_text() else {
                    host.notify(tr!("ai_chat.no_editor").to_string());
                    return;
                };
                host.select_in_editor(selection.end..selection.end);
                host.insert_text(&same_line_ends(&text, &code));
            }
            BlockAction::Replace(code) => match host.active_text() {
                Some((text, selection)) if selection.end > selection.start => {
                    host.insert_text(&same_line_ends(&text, &code))
                }
                Some(_) => host.notify(tr!("ai_chat.no_selection").to_string()),
                None => host.notify(tr!("ai_chat.no_editor").to_string()),
            },
            BlockAction::Diff(code) => {
                let (Some((text, selection)), Some(path)) =
                    (host.active_text(), host.active_file())
                else {
                    host.notify(tr!("ai_chat.no_file").to_string());
                    return;
                };
                let whole = selection.end <= selection.start;
                let range = match whole {
                    true => 0..text.len(),
                    false => selection,
                };
                let mut code = same_line_ends(&text, &code);
                if whole && text.ends_with('\n') && !code.ends_with('\n') {
                    code.push_str(if text.ends_with("\r\n") { "\r\n" } else { "\n" });
                }
                let mut new = text.clone();
                new.replace_range(range.clone(), &code);
                host.open_diff(crate::diff_tab::DiffRequest {
                    path: relative(host.root(), &path),
                    left_title: tr!("ai_chat.current").to_string(),
                    right_title: tr!("ai_chat.ai_suggestion").to_string(),
                    old: text.clone(),
                    new,
                    checks: None,
                });
                self.apply = Some(Apply {
                    path,
                    before: text,
                    range,
                    code,
                });
            }
            BlockAction::NewFile(language, code) => {
                self.new_file = Some(NewFile {
                    name: markdown::suggested_name(&language),
                    code,
                    error: None,
                });
            }
        }
    }

    /// Applies the code block whose diff is shown, to the text the diff was made from.
    fn apply(&mut self, host: &mut dyn Host) {
        let Some(apply) = self.apply.take() else {
            return;
        };
        host.open_file(apply.path.clone());
        let same = host.active_file().as_ref() == Some(&apply.path)
            && host.active_text().is_some_and(|(t, _)| t == apply.before);
        if !same {
            host.notify(tr!("ai_chat.file_changed").to_string());
            return;
        }
        host.select_in_editor(apply.range.clone());
        host.insert_text(&apply.code);
        host.notify(tr!("ai_chat.applied").to_string());
    }

    fn header(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let resolved = self.resolved();
        let mut new = false;
        let mut switch = None;
        let mut delete = None;
        let mut model: Option<Option<(String, String)>> = None;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let title = match self.session.store.active() {
                Some(c) if !c.title.is_empty() => c.title.clone(),
                _ => tr!("ai_chat.new_conversation").to_string(),
            };
            ui.menu_button(RichText::new(title).strong(), |ui| {
                ui::menu_begin(ui);
                if ui::menu_item(
                    ui,
                    Some("add"),
                    tr!("ai_chat.new_conversation"),
                    None,
                    false,
                )
                .clicked()
                {
                    new = true;
                    ui.close();
                }
                if let Some(c) = self.session.store.active() {
                    if ui::menu_item(ui, Some("edit"), tr!("ai_chat.rename"), None, false).clicked()
                    {
                        self.rename = Some((c.id, c.title.clone()));
                        ui.close();
                    }
                    if ui::menu_item(ui, Some("delete"), tr!("ai_chat.delete"), None, true)
                        .clicked()
                    {
                        delete = Some(c.id);
                        ui.close();
                    }
                }
                if !self.session.store.conversations.is_empty() {
                    ui::menu_separator(ui);
                    ui::menu_title(ui, tr!("ai_chat.conversations"));
                }
                let active = self.session.store.active;
                for c in &self.session.store.conversations {
                    let title = match c.title.is_empty() {
                        true => tr!("ai_chat.new_conversation"),
                        false => c.title.as_str(),
                    };
                    let icon = (active == Some(c.id)).then_some("greenCheckmark");
                    if ui::menu_item(ui, icon, title, None, false).clicked() {
                        switch = Some(c.id);
                        ui.close();
                    }
                }
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::icon_button(ui, "add", tr!("ai_chat.new_conversation")).clicked() {
                    new = true;
                }
                let label = match &resolved {
                    Some((p, m)) => format!("{} · {m}", p.name),
                    None => tr!("ai_chat.no_model").to_string(),
                };
                let providers = self.providers();
                let (list, chat) = (providers.list.clone(), providers.chat.clone());
                ui.menu_button(RichText::new(label).small(), |ui| {
                    ui::menu_begin(ui);
                    if let Some((p, m)) = &chat {
                        let text =
                            trf!("ai_chat.default_model", model = format!("{} · {m}", p.name));
                        if ui::menu_item(ui, None, &text, None, false).clicked() {
                            model = Some(None);
                            ui.close();
                        }
                    }
                    for p in &list {
                        ui::menu_separator(ui);
                        ui::menu_title(ui, &p.name);
                        if p.models.is_empty() {
                            ui::menu_entry(ui, None, tr!("ai_chat.no_models"), None, false, false);
                        }
                        for m in &p.models {
                            let chosen = resolved
                                .as_ref()
                                .is_some_and(|(rp, rm)| rp.id == p.id && rm == m);
                            let icon = chosen.then_some("greenCheckmark");
                            if ui::menu_item(ui, icon, m, None, false).clicked() {
                                model = Some(Some((p.id.clone(), m.clone())));
                                ui.close();
                            }
                        }
                    }
                })
                .response
                .on_hover_text(tr!("ai_chat.provider_model"));
            });
        });
        if new {
            self.new_conversation();
        }
        if let Some(id) = switch {
            self.session.store.active = Some(id);
            self.save();
        }
        if let Some(id) = delete {
            self.session.delete(id);
            self.save();
        }
        if let Some(choice) = model {
            self.choose_model(choice);
        }
        let _ = host;
    }

    fn empty_state(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        ui.vertical_centered(|ui| {
            ui.add_space(40.0);
            ui.add(ui::icon(ui, "aiAssistant").fit_to_exact_size(egui::vec2(32.0, 32.0)));
            ui.add_space(8.0);
            ui.label(RichText::new(tr!("ai_chat.not_set_up")).strong());
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(tr!("ai_chat.not_set_up_hint")).color(t.text_secondary),
                )
                .wrap(),
            );
            ui.add_space(12.0);
            if ui::primary_button(ui, tr!("ai_chat.set_up")).clicked() {
                host.open_ai_settings();
            }
        });
    }

    /// A chip of the context: its text, whether it is on; clicked, and its cross clicked.
    fn chip(ui: &mut egui::Ui, icon: &str, text: &str, on: bool, closable: bool) -> (bool, bool) {
        let t = ui::theme(ui.ctx());
        let color = if on { t.text } else { t.text_disabled };
        let mut rich = RichText::new(text).small().color(color);
        if !on {
            rich = rich.strikethrough();
        }
        let button = egui::Button::image_and_text(
            ui::icon(ui, icon).fit_to_exact_size(egui::vec2(12.0, 12.0)),
            rich,
        )
        .selected(on)
        .corner_radius(10.0);
        let clicked = ui.add(button).clicked();
        let closed = closable && ui.small_button("×").clicked();
        (clicked, closed)
    }

    fn chips(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let problems = self.problem_count(host);
        let state = host.editor_state();
        let active = host.active_file();
        let mut remove = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            if let Some(path) = &active {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let (clicked, _) = Self::chip(ui, "editorOnly", &name, !self.skip_file, false);
                if clicked {
                    self.skip_file = !self.skip_file;
                }
            }
            if let Some(selection) = state.as_ref().and_then(|s| s.selection.as_ref())
                && !selection.is_empty()
            {
                let lines = selection.lines().count().max(1);
                let text = trf!("ai_chat.selection_lines", lines = lines);
                let (clicked, _) =
                    Self::chip(ui, "editorPreview", &text, !self.skip_selection, false);
                if clicked {
                    self.skip_selection = !self.skip_selection;
                }
            }
            if problems > 0 {
                let text = trf!("ai_chat.problems_count", count = problems);
                let (clicked, _) = Self::chip(ui, "problems", &text, self.attach_problems, false);
                if clicked {
                    self.attach_problems = !self.attach_problems;
                }
            }
            for (i, path) in self.files.iter().enumerate() {
                let name = path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let (_, closed) = Self::chip(ui, "editorOnly", &name, true, true);
                if closed {
                    remove = Some(i);
                }
            }
            if ui
                .small_button("@")
                .on_hover_text(tr!("ai_chat.attach_file"))
                .clicked()
            {
                self.picker = Some(Picker::default());
            }
        });
        if let Some(i) = remove {
            self.files.remove(i);
        }
    }

    fn input_panel(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        if let Some(apply) = &self.apply {
            let name = apply
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let mut go = None;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(trf!("ai_chat.diff_shown", file = name))
                        .small()
                        .color(t.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::button(ui, tr!("ai_chat.discard")).clicked() {
                        go = Some(false);
                    }
                    if ui::primary_button(ui, tr!("ai_chat.apply")).clicked() {
                        go = Some(true);
                    }
                });
            });
            match go {
                Some(true) => self.apply(host),
                Some(false) => self.apply = None,
                None => {}
            }
            ui.add_space(4.0);
        }
        if self.translate.is_some() {
            self.translate_row(ui, host);
        }
        self.chips(ui, host);
        ui.add_space(4.0);
        let id = egui::Id::unique("ai_chat_input");
        let focused = ui.memory(|m| m.has_focus(id));
        let enter = focused
            && ui.input_mut(|i| {
                !i.modifiers.shift
                    && !i.modifiers.ctrl
                    && i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)
            });
        let edit = ui.add(
            egui::TextEdit::multiline(&mut self.input)
                .id(id)
                .hint_text(tr!("ai_chat.ask_hint"))
                .desired_rows(3)
                .desired_width(f32::INFINITY),
        );
        if std::mem::take(&mut self.focus_input) {
            edit.request_focus();
        }
        if edit.changed() && self.input.ends_with('@') {
            let before = self.input[..self.input.len() - 1].chars().next_back();
            if before.is_none_or(char::is_whitespace) {
                self.input.pop();
                self.picker = Some(Picker::default());
            }
        }
        ui.add_space(4.0);
        let mut send = enter;
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr!("ai_chat.enter_hint"))
                    .small()
                    .color(t.text_secondary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.session.streaming() {
                    if ui::button(ui, tr!("ai_chat.stop")).clicked() {
                        self.session.stop();
                        self.save();
                    }
                } else if ui::primary_button(ui, tr!("ai_chat.send")).clicked() {
                    send = true;
                }
            });
        });
        if send {
            self.send(host);
            self.focus_input = true;
        }
    }

    fn translate_row(&mut self, ui: &mut egui::Ui, host: &mut dyn Host) {
        let Some(translate) = &mut self.translate else {
            return;
        };
        let mut go = false;
        let mut cancel = false;
        ui.label(RichText::new(tr!("ai_chat.translate_to")).small());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
            for language in LANGUAGES {
                if ui
                    .selectable_label(translate.language == language, language)
                    .clicked()
                {
                    translate.language = language.to_string();
                }
            }
        });
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut translate.language)
                    .hint_text(tr!("ai_chat.other_language"))
                    .desired_width(160.0),
            );
            if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                go = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::button(ui, tr!("cancel")).clicked() {
                    cancel = true;
                }
                if ui::primary_button(ui, tr!("ai_chat.translate")).clicked() {
                    go = true;
                }
            });
        });
        ui.add_space(4.0);
        if cancel {
            self.translate = None;
        } else if go && !translate.language.trim().is_empty() {
            let Some(translate) = self.translate.take() else {
                return;
            };
            let target = translate.language.trim().to_string();
            self.run_action(
                Action::Translate,
                &translate.code,
                &[],
                Some(&target),
                &translate.config,
                &translate.model,
                host,
            );
        }
    }

    fn conversation(&mut self, ui: &mut egui::Ui) -> (Option<BlockAction>, Option<TurnAction>) {
        let t = ui::theme(ui.ctx());
        let mut block = None;
        let mut turn_action = None;
        let Self {
            session, markdown, ..
        } = self;
        egui::ScrollArea::vertical()
            .id_salt("ai_chat_turns")
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                ui.add_space(6.0);
                let Some(c) = session.store.active() else {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        ui.add(
                            ui::icon(ui, "aiAssistant").fit_to_exact_size(egui::vec2(28.0, 28.0)),
                        );
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(tr!("ai_chat.welcome")).color(t.text_secondary),
                            )
                            .wrap(),
                        );
                    });
                    return;
                };
                let streaming = session.streaming_in(c.id);
                let last_user = c.turns.iter().rposition(|t| t.role == Role::User);
                let last = c.turns.len().saturating_sub(1);
                for (i, turn) in c.turns.iter().enumerate() {
                    ui.push_id(("ai_turn", c.id, i), |ui| match (turn.role, turn.error) {
                        (Role::User, _) => {
                            egui::Frame::new()
                                .fill(t.hover)
                                .corner_radius(6.0)
                                .inner_margin(egui::Margin::symmetric(8, 6))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.add(
                                        egui::Label::new(turn.content.as_str())
                                            .wrap()
                                            .selectable(true),
                                    );
                                });
                            if Some(i) == last_user
                                && !streaming
                                && ui::icon_button(ui, "edit", tr!("ai_chat.edit_resend")).clicked()
                            {
                                turn_action = Some(TurnAction::Edit);
                            }
                        }
                        (Role::Assistant, true) => {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(turn.content.as_str()).color(t.error),
                                )
                                .wrap()
                                .selectable(true),
                            );
                            if i == last
                                && !streaming
                                && ui::button(ui, tr!("ai_chat.retry")).clicked()
                            {
                                turn_action = Some(TurnAction::Regenerate);
                            }
                        }
                        (Role::Assistant, false) => {
                            let open = streaming && i == last;
                            answer(ui, markdown, &turn.content, open, &mut block);
                            if i == last && !streaming {
                                ui.horizontal(|ui| {
                                    if ui::icon_button(ui, "refresh", tr!("ai_chat.regenerate"))
                                        .clicked()
                                    {
                                        turn_action = Some(TurnAction::Regenerate);
                                    }
                                    if let Some(usage) = c.usage {
                                        ui.label(
                                            RichText::new(trf!(
                                                "ai_chat.tokens",
                                                input = count(usage.input),
                                                output = count(usage.output)
                                            ))
                                            .small()
                                            .color(t.text_secondary),
                                        );
                                    }
                                });
                            }
                        }
                    });
                    ui.add_space(8.0);
                }
                if streaming {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            RichText::new(tr!("ai_chat.answering"))
                                .small()
                                .color(t.text_secondary),
                        );
                    });
                }
            });
        (block, turn_action)
    }
}

/// An answer: its Markdown, and its code blocks with their buttons once they are complete.
fn answer(
    ui: &mut egui::Ui,
    cache: &mut CommonMarkCache,
    text: &str,
    streaming: bool,
    block: &mut Option<BlockAction>,
) {
    let t = ui::theme(ui.ctx());
    for (b, segment) in markdown::segments(text).into_iter().enumerate() {
        ui.push_id(("ai_segment", b), |ui| match segment {
            Segment::Text(text) => {
                CommonMarkViewer::new().show(ui, cache, &text);
            }
            Segment::Code {
                language,
                code,
                closed,
            } => {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.label(
                        RichText::new(if language.is_empty() {
                            "code"
                        } else {
                            &language
                        })
                        .small()
                        .color(t.text_secondary),
                    );
                    if !closed && streaming {
                        return;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let buttons: [BlockButton; 5] = [
                            ("openNewTab", tr!("ai_chat.new_file"), |l, c| {
                                BlockAction::NewFile(l, c)
                            }),
                            ("sideBySide", tr!("ai_chat.show_diff"), |_, c| {
                                BlockAction::Diff(c)
                            }),
                            ("edit", tr!("ai_chat.replace_selection"), |_, c| {
                                BlockAction::Replace(c)
                            }),
                            ("add", tr!("ai_chat.insert_caret"), |_, c| {
                                BlockAction::Insert(c)
                            }),
                            ("copy", tr!("ai_chat.copy"), |_, c| BlockAction::Copy(c)),
                        ];
                        for (icon, tip, make) in buttons {
                            if ui::icon_button(ui, icon, tip).clicked() {
                                *block = Some(make(language.clone(), code.clone()));
                            }
                        }
                    });
                });
                let fenced = format!("```{language}\n{code}\n```");
                CommonMarkViewer::new().show(ui, cache, &fenced);
            }
        });
    }
}

impl BuiltinPlugin for ChatPlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        PLUGIN
    }
    fn name(&self) -> &'static str {
        tr!("ai_chat.ai_assistant")
    }
    fn description(&self) -> &'static str {
        tr!("ai_chat.description")
    }
    fn icon(&self) -> &'static str {
        "aiAssistant"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        if self.root.as_deref() != Some(host.root()) {
            self.session.stop();
            self.root = Some(host.root().to_path_buf());
            self.session.store = self
                .file()
                .map(|f| store::Store::load(&f))
                .unwrap_or_default();
            self.files.clear();
            self.apply = None;
            self.translate = None;
            self.choice = None;
            self.problems = None;
        }
        let polled = self.session.poll();
        if polled.changed {
            ctx.request_repaint();
        }
        if polled.finished {
            self.save();
        }
        if self.session.streaming() {
            ctx.request_repaint_after(Duration::from_millis(60));
        }
    }

    fn shortcuts(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        for action in Action::ALL {
            if crate::keymap::pressed(ctx, action.id()) {
                self.action(action, host);
            }
        }
    }

    fn commands(&self) -> Vec<Command> {
        let mut commands = vec![Command {
            id: OPEN,
            label: tr!("ai_chat.open_assistant").to_string(),
        }];
        commands.extend(Action::ALL.map(|a| Command {
            id: a.id(),
            label: format!("{}: {}", tr!("ai_chat.ai_actions"), a.label()),
        }));
        commands
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        if id == OPEN {
            host.show_tool_window(&TOOL_WINDOWS[0]);
            self.focus_input = true;
        } else if let Some(action) = Action::from_id(id) {
            self.action(action, host);
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        egui::Panel::top("ai_chat_header")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(6, 4)))
            .show_separator_line(true)
            .show(ui, |ui| self.header(ui, host));
        // Translate may wait for its language with the actions set up and the chat not.
        if self.resolved().is_none() && !self.session.streaming() && self.translate.is_none() {
            self.empty_state(ui, host);
            return;
        }
        egui::Panel::bottom("ai_chat_input")
            .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                left: 8,
                right: 8,
                top: 6,
                bottom: 8,
            }))
            .show_separator_line(true)
            .show(ui, |ui| self.input_panel(ui, host));
        let (block, turn) = egui::CentralPanel::default()
            .frame(egui::Frame::NONE.inner_margin(egui::Margin::symmetric(8, 0)))
            .show(ui, |ui| self.conversation(ui))
            .inner;
        if let Some(action) = block {
            self.block_action(action, ui.ctx(), host);
        }
        match turn {
            Some(TurnAction::Regenerate) => self.regenerate(host),
            Some(TurnAction::Edit) => {
                if let Some(text) = self.session.edit_last() {
                    self.input = text;
                    self.focus_input = true;
                    self.save();
                }
            }
            None => {}
        }
    }

    fn windows(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.rename_dialog(ctx);
        self.new_file_dialog(ctx, host);
        self.picker_dialog(ctx, host);
    }
}

impl ChatPlugin {
    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some((id, title)) = &mut self.rename else {
            return;
        };
        let modal = ui::modal(ctx, "ai_chat_rename").show(ctx, |ui| {
            ui.set_width(380.0);
            ui::dialog_title(ui, tr!("ai_chat.rename_conversation"));
            let field = ui.add(
                egui::TextEdit::singleline(title)
                    .id_salt("ai_chat_rename_title")
                    .desired_width(f32::INFINITY),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            ui::dialog_buttons(ui, tr!("ai_chat.rename"))
        });
        let (ok, cancel) = modal.inner;
        if ok && !title.trim().is_empty() {
            let (id, title) = (*id, title.clone());
            self.session.store.rename(id, &title);
            self.rename = None;
            self.save();
        } else if cancel || modal.should_close() {
            self.rename = None;
        }
    }

    fn new_file_dialog(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(new_file) = &mut self.new_file else {
            return;
        };
        let t = ui::theme(ctx);
        let modal = ui::modal(ctx, "ai_chat_new_file").show(ctx, |ui| {
            ui.set_width(420.0);
            ui::dialog_title(ui, tr!("ai_chat.new_file_title"));
            let field = ui.add(
                egui::TextEdit::singleline(&mut new_file.name)
                    .id_salt("ai_chat_new_file_name")
                    .hint_text(tr!("ai_chat.new_file_hint"))
                    .desired_width(f32::INFINITY),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if let Some(error) = &new_file.error {
                ui.label(RichText::new(error).small().color(t.error));
            }
            ui::dialog_buttons(ui, tr!("ai_chat.create"))
        });
        let (ok, cancel) = modal.inner;
        if ok && !new_file.name.trim().is_empty() {
            let path = host.root().join(new_file.name.trim());
            if path.exists() {
                new_file.error = Some(tr!("ai_chat.file_exists").to_string());
                return;
            }
            let mut code = new_file.code.clone();
            if !code.ends_with('\n') {
                code.push('\n');
            }
            let written = path
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|()| std::fs::write(&path, code));
            match written {
                Ok(()) => {
                    self.new_file = None;
                    host.reload_files();
                    host.open_file(path);
                }
                Err(e) => new_file.error = Some(e.to_string()),
            }
        } else if cancel || modal.should_close() {
            self.new_file = None;
        }
    }

    fn picker_dialog(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let t = ui::theme(ctx);
        let root = host.root().to_path_buf();
        let found: Vec<PathBuf> = host
            .find_files(&picker.query)
            .into_iter()
            .take(30)
            .collect();
        picker.selected = picker.selected.min(found.len().saturating_sub(1));
        let mut chosen = None;
        let (down, up, enter, escape) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if down && picker.selected + 1 < found.len() {
            picker.selected += 1;
        }
        if up {
            picker.selected = picker.selected.saturating_sub(1);
        }
        if enter {
            chosen = found.get(picker.selected).cloned();
        }
        let modal = ui::modal(ctx, "ai_chat_picker").show(ctx, |ui| {
            ui.set_width(460.0);
            ui::dialog_title(ui, tr!("ai_chat.attach_file"));
            let field = ui.add(
                egui::TextEdit::singleline(&mut picker.query)
                    .id_salt("ai_chat_picker_query")
                    .hint_text(tr!("ai_chat.search_files"))
                    .desired_width(f32::INFINITY),
            );
            if !field.has_focus() && !field.lost_focus() {
                field.request_focus();
            }
            if field.changed() {
                picker.selected = 0;
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, path) in found.iter().enumerate() {
                        let (rect, response) = ui::row(ui, i == picker.selected);
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        let end = ui::paint_text(
                            ui,
                            rect,
                            rect.left() + 8.0,
                            &name,
                            t.text,
                            egui::FontId::proportional(13.0),
                        );
                        let folder = path
                            .parent()
                            .map(|p| relative(&root, p))
                            .unwrap_or_default();
                        ui::paint_text(
                            ui,
                            rect,
                            end + 8.0,
                            &folder,
                            t.text_secondary,
                            egui::FontId::proportional(12.0),
                        );
                        if response.clicked() {
                            chosen = Some(path.clone());
                        }
                    }
                });
        });
        if let Some(path) = chosen {
            if !self.files.contains(&path) {
                self.files.push(path);
            }
            self.picker = None;
            self.focus_input = true;
        } else if escape || modal.should_close() {
            self.picker = None;
            self.focus_input = true;
        }
    }
}
