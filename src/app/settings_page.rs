//! The Settings dialog: a sidebar over its whole height, with a searchable tree of pages, and on
//! the right the page under its breadcrumb, above OK, Cancel and Apply. The pages edit a draft
//! of the settings: nothing changes before Apply or OK, and Cancel forgets the draft.

use super::{Ide, SHORTCUTS, Settings};
use crate::keymap::{self, Combo};
use crate::ui::{self, Theme};
use eframe::egui::{self, Align, FontId, Layout, Rect, RichText, Sense, UiBuilder, pos2, vec2};
use std::collections::BTreeSet;

const TREE_WIDTH: f32 = 264.0;
const TITLE_HEIGHT: f32 = 40.0;
const TREE_ROW: f32 = 26.0;
const LABEL_WIDTH: f32 = 130.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(super) enum Page {
    AppearanceBehavior,
    Appearance,
    LanguageRegion,
    Keymap,
    Editor,
    EditorGeneral,
    LiveTemplates,
    Todo,
    Fonts,
    Plugins,
    Languages,
    JavaScript,
    Rust,
    Build,
    RunTools,
    Tools,
    AiAssistant,
    Sync,
}

impl Page {
    /// The tree, in the order it is shown: each page and the group it belongs to.
    pub(super) const TREE: [(Page, Option<Page>); 18] = [
        (Page::AppearanceBehavior, None),
        (Page::Appearance, Some(Page::AppearanceBehavior)),
        (Page::Fonts, Some(Page::AppearanceBehavior)),
        (Page::LanguageRegion, Some(Page::AppearanceBehavior)),
        (Page::Keymap, None),
        (Page::Editor, None),
        (Page::EditorGeneral, Some(Page::Editor)),
        (Page::LiveTemplates, Some(Page::Editor)),
        (Page::Todo, Some(Page::Editor)),
        (Page::Plugins, None),
        (Page::Languages, None),
        (Page::JavaScript, Some(Page::Languages)),
        (Page::Rust, Some(Page::Languages)),
        (Page::Build, None),
        (Page::RunTools, Some(Page::Build)),
        (Page::Tools, None),
        (Page::AiAssistant, Some(Page::Tools)),
        (Page::Sync, None),
    ];

    pub(super) fn title(self) -> &'static str {
        match self {
            Page::AppearanceBehavior => tr!("appearance_behavior"),
            Page::Appearance => tr!("appearance"),
            Page::LanguageRegion => tr!("language_region"),
            Page::Keymap => tr!("keymap"),
            Page::Editor => tr!("editor"),
            Page::EditorGeneral => tr!("general"),
            Page::LiveTemplates => tr!("live_templates"),
            Page::Todo => tr!("todo.todo"),
            Page::Fonts => tr!("fonts"),
            Page::Plugins => tr!("plugins"),
            Page::Languages => tr!("languages_frameworks"),
            Page::JavaScript => tr!("javascript_typescript"),
            Page::Rust => tr!("rust"),
            Page::Build => tr!("build_execution_deployment"),
            Page::RunTools => tr!("run_tools"),
            Page::Tools => tr!("ai.tools"),
            Page::AiAssistant => tr!("ai.assistant"),
            Page::Sync => tr!("settings_sync"),
        }
    }

    fn parent(self) -> Option<Page> {
        Page::TREE
            .iter()
            .find(|(p, _)| *p == self)
            .and_then(|(_, parent)| *parent)
    }

    fn children(self) -> impl Iterator<Item = Page> {
        Page::TREE
            .iter()
            .filter(move |(_, parent)| *parent == Some(self))
            .map(|(p, _)| *p)
    }

    fn is_group(self) -> bool {
        self.children().next().is_some()
    }

    /// The words of the options of the page, for the search of the tree.
    fn keywords(self) -> Vec<&'static str> {
        match self {
            Page::Appearance => vec![tr!("theme"), "Islands", "Material", "Dark", "Light"],
            Page::LanguageRegion => {
                let mut words = vec![tr!("interface_language")];
                words.extend(
                    crate::i18n::identifiers()
                        .into_iter()
                        .map(crate::i18n::name),
                );
                words
            }
            Page::Keymap => (keymap::ACTIONS.iter().map(|action| action.label.get()))
                .chain(SHORTCUTS.iter().map(|(_, action)| action.get()))
                .collect(),
            Page::EditorGeneral => vec![
                tr!("mouse_control"),
                tr!("wheel"),
                tr!("zoom"),
                tr!("code_display"),
                tr!("inlay_hints"),
                tr!("sticky_lines"),
                tr!("breadcrumbs"),
                tr!("spell_checking"),
                tr!("check_before_commit"),
            ],
            Page::Fonts => vec![
                tr!("font_2"),
                tr!("size"),
                tr!("zoom"),
                "Source Sans 3",
                "Inter",
                "Source Code Pro",
                "JetBrains Mono",
                "Roboto Mono",
                tr!("theme"),
                "Google Fonts",
                "Fontsource",
            ],
            Page::Plugins => vec![tr!("extensions"), "Git", "Markdown"],
            Page::JavaScript => vec![
                "TypeScript",
                "typescript-language-server",
                tr!("language_server"),
            ],
            Page::Rust => vec!["rust-analyzer", "cargo", tr!("language_server")],
            Page::RunTools => vec!["cargo", "python", "java", "node", "tsx", "F5"],
            Page::Todo => vec!["FIXME", tr!("todo.patterns")],
            Page::AiAssistant => vec![
                "AI",
                "Anthropic",
                "Claude",
                "OpenAI",
                "Gemini",
                "Mistral",
                "Ollama",
                "OpenRouter",
                tr!("ai.inline_completion"),
                tr!("ai.api_key"),
            ],
            Page::LiveTemplates => vec![
                tr!("live_templates"),
                tr!("postfix_templates"),
                tr!("surround_with"),
                tr!("abbreviation"),
            ],
            Page::Sync => vec![
                tr!("export_settings"),
                tr!("import_settings"),
                tr!("sync_folder"),
                "OneDrive",
                "Dropbox",
            ],
            _ => Vec::new(),
        }
    }

    fn matches(self, filter: &str) -> bool {
        filter.is_empty()
            || self.title().to_lowercase().contains(filter)
            || self
                .keywords()
                .iter()
                .any(|k| k.to_lowercase().contains(filter))
    }
}

/// What the pages edit before it is applied.
#[derive(Clone, PartialEq, Debug)]
pub(super) struct Draft {
    pub theme: crate::theme::Choice,
    pub font_size: f32,
    /// The size of the code in presentation mode (View > Appearance).
    pub presentation_font_size: f32,
    pub wheel_zoom_off: bool,
    pub inlay_hints_off: bool,
    pub sticky_lines_off: bool,
    pub breadcrumbs_off: bool,
    pub spellcheck_off: bool,
    pub spellcheck_names_off: bool,
    pub commit_check_off: bool,
    pub remote_schemas_off: bool,
    pub templates: Vec<crate::languages::templates::Template>,
    pub todo_patterns: Vec<crate::features::todo::patterns::Pattern>,
    pub fonts: ui::Fonts,
    /// Identifier of the language of the interface.
    pub language: String,
    pub disabled_builtins: BTreeSet<String>,
    pub enabled_plugins: BTreeSet<String>,
    pub keymap: keymap::Overrides,
    /// The AI assistant, and the API keys typed and not applied yet.
    pub ai: crate::features::ai::settings::Draft,
}

impl Draft {
    pub(super) fn of(settings: &Settings) -> Self {
        Self {
            theme: settings.theme_choice(),
            font_size: settings.font_size,
            presentation_font_size: match settings.presentation_font_size {
                size if size >= 8.0 => size,
                _ => super::appearance::PRESENTATION_FONT_SIZE,
            },
            wheel_zoom_off: settings.wheel_zoom_off,
            inlay_hints_off: settings.inlay_hints_off,
            sticky_lines_off: settings.sticky_lines_off,
            breadcrumbs_off: settings.breadcrumbs_off,
            spellcheck_off: settings.spellcheck_off,
            spellcheck_names_off: settings.spellcheck_names_off,
            commit_check_off: settings.commit_check_off,
            remote_schemas_off: settings.remote_schemas_off,
            templates: crate::languages::templates::user().to_vec(),
            todo_patterns: crate::features::todo::patterns::user().to_vec(),
            fonts: settings.fonts.clone(),
            language: crate::i18n::current().to_string(),
            disabled_builtins: settings.disabled_builtins.clone(),
            enabled_plugins: settings.enabled_plugins.clone(),
            keymap: settings.keymap.clone(),
            ai: crate::features::ai::settings::Draft::of(&settings.ai),
        }
    }

    /// Whether the options of a page differ from `other`.
    fn page_differs(&self, other: &Draft, page: Page) -> bool {
        match page {
            Page::Appearance => {
                self.theme != other.theme
                    || self.presentation_font_size != other.presentation_font_size
            }
            Page::LanguageRegion => self.language != other.language,
            Page::Keymap => self.keymap != other.keymap,
            Page::EditorGeneral => {
                self.wheel_zoom_off != other.wheel_zoom_off
                    || self.inlay_hints_off != other.inlay_hints_off
                    || self.sticky_lines_off != other.sticky_lines_off
                    || self.breadcrumbs_off != other.breadcrumbs_off
                    || self.spellcheck_off != other.spellcheck_off
                    || self.spellcheck_names_off != other.spellcheck_names_off
                    || self.commit_check_off != other.commit_check_off
                    || self.remote_schemas_off != other.remote_schemas_off
            }
            Page::LiveTemplates => self.templates != other.templates,
            Page::Todo => self.todo_patterns != other.todo_patterns,
            Page::AiAssistant => self.ai != other.ai,
            Page::Fonts => self.font_size != other.font_size || self.fonts != other.fonts,
            Page::Plugins => {
                self.disabled_builtins != other.disabled_builtins
                    || self.enabled_plugins != other.enabled_plugins
            }
            _ => false,
        }
    }

    /// Puts back the options of a page as they are in `other`.
    fn reset_page(&mut self, other: &Draft, page: Page) {
        match page {
            Page::Appearance => {
                self.theme = other.theme.clone();
                self.presentation_font_size = other.presentation_font_size;
            }
            Page::LanguageRegion => self.language = other.language.clone(),
            Page::Keymap => self.keymap = other.keymap.clone(),
            Page::EditorGeneral => {
                self.wheel_zoom_off = other.wheel_zoom_off;
                self.inlay_hints_off = other.inlay_hints_off;
                self.sticky_lines_off = other.sticky_lines_off;
                self.breadcrumbs_off = other.breadcrumbs_off;
                self.spellcheck_off = other.spellcheck_off;
                self.spellcheck_names_off = other.spellcheck_names_off;
                self.commit_check_off = other.commit_check_off;
                self.remote_schemas_off = other.remote_schemas_off;
            }
            Page::LiveTemplates => self.templates = other.templates.clone(),
            Page::Todo => self.todo_patterns = other.todo_patterns.clone(),
            Page::AiAssistant => self.ai = other.ai.clone(),
            Page::Fonts => {
                self.font_size = other.font_size;
                self.fonts = other.fonts.clone();
            }
            Page::Plugins => {
                self.disabled_builtins = other.disabled_builtins.clone();
                self.enabled_plugins = other.enabled_plugins.clone();
            }
            _ => {}
        }
    }
}

/// A tool F5 runs, and whether it is on the PATH.
#[derive(Clone, Debug)]
pub(super) struct RunTool {
    pub language: &'static str,
    pub command: &'static str,
    pub found: bool,
}

/// Whether a program can be started by its name.
fn on_path(program: &str) -> bool {
    let names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|ext| format!("{program}.{ext}"))
            .collect()
    } else {
        vec![program.to_string()]
    };
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| names.iter().any(|n| dir.join(n).is_file()))
    })
}

pub(super) fn run_tools() -> Vec<RunTool> {
    [
        ("Rust", "cargo run", "cargo"),
        ("Python", "python -u <file>", "python"),
        ("Java", "java <file>", "java"),
        ("JavaScript", "node <file>", "node"),
        ("TypeScript", "tsx <file>", "tsx"),
    ]
    .into_iter()
    .map(|(language, command, program)| RunTool {
        language,
        command,
        found: on_path(program),
    })
    .collect()
}

/// A child `Ui` that fills `rect` top to bottom.
fn child(ui: &mut egui::Ui, rect: Rect) -> egui::Ui {
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

/// A line of a form: the label in a column, then the control.
pub(super) fn form_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL_WIDTH, 24.0), Sense::hover());
        let t = ui::theme(ui.ctx());
        ui::paint_text(
            ui,
            rect,
            rect.left(),
            label,
            t.text,
            FontId::proportional(13.0),
        );
        add(ui)
    })
    .inner
}

/// A titled group of options, as IntelliJ separates them: a title and a line.
pub(super) fn group(ui: &mut egui::Ui, t: &Theme, title: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(ui::semibold(13.0)));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
        ui.painter().hline(
            rect.left() + 6.0..=rect.right(),
            rect.center().y,
            egui::Stroke::new(1.0_f32, t.separator),
        );
    });
    ui.add_space(2.0);
}

pub(super) fn note(ui: &mut egui::Ui, t: &Theme, text: &str) {
    ui.add(egui::Label::new(RichText::new(text).small().color(t.text_secondary)).wrap());
}

impl Ide {
    /// Opens the dialog on a page, with a fresh draft of the settings.
    pub(super) fn open_settings(&mut self, page: Page) {
        self.settings_page = page;
        self.settings_draft = Draft::of(&self.settings);
        self.settings_original = self.settings_draft.clone();
        self.settings_filter.clear();
        self.run_tools = run_tools();
        self.show_settings = true;
        self.settings_fresh = true;
    }

    /// Makes the draft the settings.
    pub(super) fn apply_settings(&mut self, ctx: &egui::Context) {
        // The keys typed go to the credential store, never to the settings.
        if let Err(e) = crate::features::ai::settings::apply_keys(
            &mut self.settings_draft.ai,
            &self.settings_original.ai.settings,
        ) {
            self.status = trf!("error_detail", e = e);
        }
        let draft = self.settings_draft.clone();
        let original = self.settings_original.clone();
        if draft.theme != original.theme
            || draft.font_size != original.font_size
            || draft.fonts != original.fonts
        {
            self.settings.set_theme_choice(&draft.theme, &self.themes);
            self.settings.font_size = draft.font_size;
            self.settings.fonts = draft.fonts.clone();
            self.apply_theme(ctx);
        }
        self.settings.presentation_font_size = draft.presentation_font_size;
        self.settings.wheel_zoom_off = draft.wheel_zoom_off;
        self.settings.inlay_hints_off = draft.inlay_hints_off;
        self.settings.sticky_lines_off = draft.sticky_lines_off;
        self.settings.breadcrumbs_off = draft.breadcrumbs_off;
        self.settings.spellcheck_off = draft.spellcheck_off;
        self.settings.spellcheck_names_off = draft.spellcheck_names_off;
        self.settings.commit_check_off = draft.commit_check_off;
        self.settings.remote_schemas_off = draft.remote_schemas_off;
        self.settings.keymap = draft.keymap.clone();
        keymap::set(&draft.keymap);
        self.settings.ai = draft.ai.settings.clone();
        crate::features::ai::settings::publish(&self.settings.ai);
        if draft.templates != original.templates
            && let Err(e) = crate::languages::templates::save(&draft.templates)
        {
            self.status = trf!("error_detail", e = format!("{e:#}"));
        }
        if draft.todo_patterns != original.todo_patterns
            && let Err(e) = crate::features::todo::patterns::save(&draft.todo_patterns)
        {
            self.status = trf!("error_detail", e = format!("{e:#}"));
        }
        if draft.language != original.language {
            self.settings.language = Some(draft.language.clone());
            crate::i18n::set(&draft.language);
        }
        let ids: Vec<&'static str> = self.builtins.iter().map(|p| p.id()).collect();
        for id in ids {
            let enabled = !draft.disabled_builtins.contains(id);
            // Its own switch: a sub-plugin keeps it while its parent is off.
            if enabled == self.settings.disabled_builtins.contains(id) {
                // Turned on or off by hand: no longer left to the IDE.
                self.auto_plugins.remove(id);
                self.set_builtin_enabled(id, enabled);
            }
        }
        self.settings.enabled_plugins = draft.enabled_plugins.clone();
        // In the project, not in the settings of the IDE.
        self.save_project_plugins();
        self.settings_original = draft;
        // At once: a window opened now reads the file.
        if let Err(e) = self.persist_settings() {
            self.status = trf!("error_detail", e = format!("{:#}", e));
        }
        self.sync_out();
        ctx.request_repaint();
    }

    /// The theme of the Appearance page: the one that is used, or a light and a dark one that
    /// follow the system, and the theme files of the user.
    fn theme_options(&mut self, ui: &mut egui::Ui, t: &Theme) {
        use crate::theme::{self, Entry};
        // A list of the themes, all of them or only the light or the dark ones.
        fn pick(
            ui: &mut egui::Ui,
            id: &str,
            themes: &[Entry],
            dark: Option<bool>,
            name: &mut String,
        ) {
            egui::ComboBox::from_id_salt(id)
                .width(220.0)
                .selected_text(name.as_str())
                .show_ui(ui, |ui| {
                    for entry in themes {
                        if dark.is_none_or(|dark| entry.theme.dark == dark) {
                            ui.selectable_value(name, entry.name.clone(), &entry.name);
                        }
                    }
                });
        }
        let all = &self.themes;
        let themes = &all.list;
        let choice = &mut self.settings_draft.theme;
        if choice.follow_system {
            form_row(ui, tr!("theme.light_label"), |ui| {
                pick(
                    ui,
                    "settings_theme_light",
                    themes,
                    Some(false),
                    &mut choice.light,
                );
            });
            form_row(ui, tr!("theme.dark_label"), |ui| {
                pick(
                    ui,
                    "settings_theme_dark",
                    themes,
                    Some(true),
                    &mut choice.dark,
                );
            });
        } else {
            // The theme, then its color scheme: a theme of Atelier has several, one of the
            // user is its own.
            let group = all
                .entry(&choice.name)
                .map(|entry| entry.group.clone())
                .unwrap_or_default();
            form_row(ui, tr!("theme_label"), |ui| {
                egui::ComboBox::from_id_salt("settings_theme")
                    .width(220.0)
                    .selected_text(group.as_str())
                    .show_ui(ui, |ui| {
                        for other in all.groups() {
                            if ui.selectable_label(other == group, other).clicked()
                                && other != group
                                && let Some(name) = all.in_group(other, &choice.name)
                            {
                                choice.name = name.to_string();
                            }
                        }
                    });
            });
            let schemes: Vec<&Entry> = themes.iter().filter(|e| e.group == group).collect();
            if schemes.len() > 1 {
                let scheme = all
                    .entry(&choice.name)
                    .map(|entry| entry.scheme.clone())
                    .unwrap_or_default();
                form_row(ui, tr!("theme.scheme_label"), |ui| {
                    egui::ComboBox::from_id_salt("settings_scheme")
                        .width(220.0)
                        .selected_text(scheme)
                        .show_ui(ui, |ui| {
                            for entry in schemes {
                                ui.selectable_value(
                                    &mut choice.name,
                                    entry.name.clone(),
                                    &entry.scheme,
                                );
                            }
                        });
                });
            }
        }
        form_row(ui, "", |ui| {
            ui::checkbox(ui, &mut choice.follow_system, tr!("theme.follow_system"));
        });
        let mut result = Ok(());
        form_row(ui, tr!("theme.files_label"), |ui| {
            if ui::button(ui, tr!("theme.new")).clicked() {
                result = self.new_theme();
            }
            if ui::button(ui, tr!("theme.open_folder")).clicked() {
                let dir = theme::dir();
                result = std::fs::create_dir_all(&dir).map_err(Into::into);
                #[cfg(windows)]
                let _ = std::process::Command::new("explorer").arg(&dir).spawn();
                #[cfg(target_os = "macos")]
                let _ = std::process::Command::new("open").arg(&dir).spawn();
                #[cfg(not(any(windows, target_os = "macos")))]
                let _ = std::process::Command::new("xdg-open").arg(&dir).spawn();
            }
        });
        self.report(result);
        note(ui, t, tr!("theme.files_note"));
        // What the theme files say that could not be used.
        for (file, problem) in &self.themes.problems {
            let name = file.file_name().unwrap_or_default().to_string_lossy();
            ui.add(
                egui::Label::new(
                    RichText::new(format!("{name}: {problem}"))
                        .small()
                        .color(t.error),
                )
                .wrap(),
            );
        }
        ui.add_space(8.0);
    }

    /// Writes the file of a new theme with the colors of the theme of the draft, opens it in
    /// the editor and picks it in the draft: it is used once the settings are applied, and
    /// follows the file from then on.
    fn new_theme(&mut self) -> anyhow::Result<()> {
        use crate::theme;
        let colors = self
            .themes
            .resolve(&self.settings_draft.theme, self.system_dark);
        let name = self.themes.free_name(tr!("theme.new_name"));
        let file = theme::create(&theme::dir(), &name, &colors)?;
        self.reload_themes();
        self.settings_draft.theme.name = name;
        self.settings_draft.theme.follow_system = false;
        self.status = trf!("theme.created", file = file.display());
        self.open_file(file);
        Ok(())
    }

    /// The live, postfix and surround templates of the user.
    fn templates_page(&mut self, ui: &mut egui::Ui, t: &Theme) {
        use crate::languages::templates::Template;
        note(ui, t, tr!("templates_hint"));
        // The postfix templates that come with the IDE.
        ui.add_space(4.0);
        group(ui, t, tr!("builtin_postfix"));
        for (name, language) in [
            ("JavaScript, TypeScript", "js"),
            ("Rust", "rs"),
            ("Java", "java"),
            ("Python", "py"),
        ] {
            let keys: Vec<String> = Template::postfix_keys(language);
            ui.label(
                RichText::new(format!("{name}: {}", keys.join("  ")))
                    .font(egui::FontId::monospace(12.0))
                    .color(t.text_secondary),
            );
        }
        ui.add_space(6.0);
        group(ui, t, tr!("your_templates"));
        if ui::button(ui, tr!("add_template")).clicked() {
            self.settings_draft
                .templates
                .push(Template::new("", "", &[], ""));
        }
        ui.add_space(6.0);
        let mut remove = None;
        let templates = &mut self.settings_draft.templates;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, template) in templates.iter_mut().enumerate() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(tr!("abbreviation"));
                            ui.add(
                                egui::TextEdit::singleline(&mut template.abbreviation)
                                    .desired_width(110.0),
                            );
                            ui.label(tr!("description"));
                            ui.add(
                                egui::TextEdit::singleline(&mut template.description)
                                    .desired_width(180.0),
                            );
                            ui.label(tr!("template_languages"));
                            let mut languages = template.languages.join(", ");
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut languages).desired_width(110.0),
                                )
                                .changed()
                            {
                                template.languages = languages
                                    .split(',')
                                    .map(|l| l.trim().to_string())
                                    .filter(|l| !l.is_empty())
                                    .collect();
                            }
                            if ui::icon_button(ui, "closeSmall", tr!("delete")).clicked() {
                                remove = Some(i);
                            }
                        });
                        ui.add(
                            egui::TextEdit::multiline(&mut template.text)
                                .font(egui::TextStyle::Monospace)
                                .desired_rows(3)
                                .desired_width(f32::INFINITY),
                        );
                        let kind = if template.is_postfix() {
                            tr!("template_kind_postfix")
                        } else if template.surrounds() {
                            tr!("template_kind_surround")
                        } else {
                            tr!("template_kind_live")
                        };
                        ui.label(RichText::new(kind).small().color(t.text_secondary));
                    });
                    ui.add_space(6.0);
                }
            });
        if let Some(i) = remove {
            self.settings_draft.templates.remove(i);
        }
    }

    /// Export and import of the settings, and the sync folder.
    fn sync_page(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let ctx = ui.ctx().clone();
        note(ui, t, tr!("settings_sync_hint"));
        ui.add_space(8.0);
        group(ui, t, tr!("export_import"));
        ui.horizontal(|ui| {
            if ui::button(ui, tr!("export_settings")).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .set_file_name(super::portable::FILE)
                    .add_filter("JSON", &["json"])
                    .save_file()
            {
                self.status = match self.export_settings_to(&path) {
                    Ok(()) => trf!("settings_exported", path = path.display()),
                    Err(e) => trf!("error_detail", e = format!("{e:#}")),
                };
            }
            if ui::button(ui, tr!("import_settings")).clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .pick_file()
            {
                self.status = match self.import_settings_from(&path, &ctx) {
                    Ok(n) => trf!("settings_imported", count = n),
                    Err(e) => trf!("error_detail", e = format!("{e:#}")),
                };
            }
        });
        ui.add_space(12.0);
        group(ui, t, tr!("sync"));
        #[derive(Clone, Copy, PartialEq)]
        enum Mode {
            Off,
            Folder,
            Gist,
        }
        let mode = if self.settings.gist_sync.on {
            Mode::Gist
        } else if self.settings.sync_folder.is_some() || self.gist.folder_chosen {
            Mode::Folder
        } else {
            Mode::Off
        };
        let mut chosen = mode;
        ui.horizontal(|ui| {
            ui::radio_value(ui, &mut chosen, Mode::Off, tr!("sync_off"));
            ui.add_space(12.0);
            ui::radio_value(ui, &mut chosen, Mode::Folder, tr!("sync_folder"));
            ui.add_space(12.0);
            ui::radio_value(ui, &mut chosen, Mode::Gist, tr!("sync_gist"));
        });
        if chosen != mode {
            self.gist.folder_chosen = chosen == Mode::Folder;
            self.settings.gist_sync.on = chosen == Mode::Gist;
            if chosen != Mode::Folder {
                self.settings.sync_folder = None;
            }
            if chosen == Mode::Gist {
                self.gist.account = None;
                self.gist.message = None;
            }
            let _ = self.persist_settings();
            if chosen == Mode::Gist {
                // Back to a Gist already connected: what changed meanwhile goes one way or the
                // other.
                self.gist_sync_now(&ctx);
            }
        }
        ui.add_space(4.0);
        match chosen {
            Mode::Off => note(ui, t, tr!("sync_off_hint")),
            Mode::Folder => self.sync_folder_ui(ui, t, &ctx),
            Mode::Gist => self.sync_gist_ui(ui, t, &ctx),
        }
    }

    /// The sync folder: where it is, and choosing another.
    fn sync_folder_ui(&mut self, ui: &mut egui::Ui, t: &Theme, ctx: &egui::Context) {
        let shown = self.settings.sync_folder.as_ref().map_or_else(
            || tr!("no_sync_folder").to_string(),
            |p| p.display().to_string(),
        );
        ui.label(RichText::new(shown).color(t.text_secondary));
        ui.horizontal(|ui| {
            if ui::button(ui, tr!("choose_folder")).clicked()
                && let Some(folder) = rfd::FileDialog::new().pick_folder()
            {
                self.settings.sync_folder = Some(folder);
                // What is in the folder wins when it is newer, else this machine writes it.
                self.sync_in(ctx);
                self.sync_out();
                let _ = self.persist_settings();
            }
            if self.settings.sync_folder.is_some() {
                if ui::button(ui, tr!("sync_now")).clicked() {
                    self.sync_in(ctx);
                    self.sync_out();
                }
                if ui::button(ui, tr!("stop_sync")).clicked() {
                    self.settings.sync_folder = None;
                    self.gist.folder_chosen = false;
                    let _ = self.persist_settings();
                }
            }
        });
    }

    /// The private Gist: the GitHub account of `gh`, the Gist, and what to do with it.
    fn sync_gist_ui(&mut self, ui: &mut egui::Ui, t: &Theme, ctx: &egui::Context) {
        use super::gist_sync::{self, Account};
        note(ui, t, tr!("sync_gist_hint"));
        ui.add_space(6.0);
        if self.gist.account.is_none() && !self.gist.checking() && !self.gist.busy() {
            self.gist_check_account(ctx);
        }
        let account = self.gist.account.clone();
        let login = match &account {
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(tr!("gist_checking")).color(t.text_secondary));
                });
                return;
            }
            Some(Account::NoCli) => {
                ui.label(RichText::new(tr!("gist_no_gh")).color(t.error));
                if ui.link(tr!("gist_check_again")).clicked() {
                    self.gist_check_account(ctx);
                }
                return;
            }
            Some(Account::SignedOut(_)) => {
                ui.label(RichText::new(tr!("gist_signed_out")).color(t.text_secondary));
                ui.horizontal(|ui| {
                    if ui::button(ui, tr!("gist_run_login")).clicked() {
                        // `gh` asks its questions in a terminal of the IDE.
                        self.show_settings = false;
                        self.set_terminal(true);
                        self.start_terminal(None);
                        self.execute("gh auth login");
                    }
                    if ui.link(tr!("gist_check_again")).clicked() {
                        self.gist.account = None;
                        self.gist_check_account(ctx);
                    }
                });
                return;
            }
            Some(Account::SignedIn(login)) => login.clone(),
        };
        ui.label(RichText::new(trf!("gist_signed_in_as", login = login)).color(t.text_secondary));
        ui.add_space(4.0);
        let busy = self.gist.busy();
        match self.settings.gist_sync.id.clone() {
            Some(id) => {
                ui.horizontal(|ui| {
                    ui.label(tr!("gist_label"));
                    ui.hyperlink_to(&id, gist_sync::page(&id));
                });
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui::button(ui, tr!("sync_now")).clicked() {
                            self.gist_sync_now(ctx);
                        }
                        if ui::button(ui, tr!("gist_push")).clicked() {
                            self.gist_push(ctx, true, false);
                        }
                        if ui::button(ui, tr!("gist_pull")).clicked() {
                            self.gist_pull(ctx);
                        }
                        if ui::button(ui, tr!("gist_disconnect")).clicked() {
                            self.gist_disconnect();
                        }
                    });
                    if busy {
                        ui.spinner();
                    }
                });
                note(ui, t, tr!("gist_disconnect_hint"));
            }
            None => {
                if self.gist.candidates.is_none() && !busy {
                    self.gist_find(ctx);
                }
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if ui::primary_button(ui, tr!("gist_create")).clicked() {
                            self.gist_push(ctx, true, false);
                        }
                    });
                    if busy {
                        ui.spinner();
                    }
                });
                let candidates = self.gist.candidates.clone().unwrap_or_default();
                for candidate in candidates.iter().take(3) {
                    ui.horizontal(|ui| {
                        let when: String = candidate
                            .updated_at
                            .replace('T', " ")
                            .chars()
                            .take(16)
                            .collect();
                        ui.label(
                            RichText::new(trf!("gist_found", when = when)).color(t.text_secondary),
                        );
                        ui.hyperlink_to(&candidate.id, gist_sync::page(&candidate.id));
                        if ui
                            .add_enabled_ui(!busy, |ui| ui::button(ui, tr!("gist_use_this")))
                            .inner
                            .clicked()
                        {
                            let id = candidate.id.clone();
                            self.gist_use(ctx, &id);
                        }
                    });
                }
                ui.add_space(4.0);
                ui.label(tr!("gist_use_existing"));
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.gist.paste)
                            .hint_text(tr!("gist_paste_hint"))
                            .desired_width(320.0),
                    );
                    let ready = !busy && !self.gist.paste.trim().is_empty();
                    if ui
                        .add_enabled_ui(ready, |ui| ui::button(ui, tr!("gist_use")))
                        .inner
                        .clicked()
                    {
                        let paste = self.gist.paste.clone();
                        self.gist_use(ctx, &paste);
                    }
                });
            }
        }
        if let Some((message, error)) = &self.gist.message {
            ui.add_space(4.0);
            let color = if *error { t.error } else { t.text_secondary };
            ui.add(egui::Label::new(RichText::new(message).color(color)).wrap());
        }
    }

    pub(super) fn settings_dialog(&mut self, ctx: &egui::Context) {
        if !self.show_settings {
            return;
        }
        let t = self.theme(ctx);
        let screen = ctx.content_rect();
        let size = vec2(
            (screen.width() - 80.0).clamp(760.0, 1040.0),
            (screen.height() - 80.0).clamp(520.0, 720.0),
        );
        let mut command = None;
        let mut builtin_command = None;
        let (mut ok, mut cancel, mut apply) = (false, false, false);
        let modal = egui::Modal::new(egui::Id::unique("settings"))
            .frame(
                // Its panes reach its edges: no room around them.
                ui::dialog_frame(ctx).inner_margin(0),
            )
            .show(ctx, |ui| {
                ui.set_width(size.x);
                ui.set_height(size.y);
                let (outer, _) = ui.allocate_exact_size(size, Sense::hover());
                // The sidebar takes the whole height of the dialog: its title, the search and
                // the tree. The page and the buttons share the rest.
                let tree =
                    Rect::from_min_max(outer.min, pos2(outer.left() + TREE_WIDTH, outer.bottom()));
                let title =
                    Rect::from_min_max(tree.min, pos2(tree.right(), tree.top() + TITLE_HEIGHT));
                // The buttons are as tall as the theme makes them: the footer leaves the same
                // room above and below them.
                let buttons = t
                    .components
                    .button
                    .height
                    .max(t.components.primary_button.height);
                let footer = Rect::from_min_max(
                    pos2(tree.right() + 1.0, outer.bottom() - buttons - 28.0),
                    outer.max,
                );
                let page = Rect::from_min_max(
                    pos2(tree.right() + 1.0, outer.top()),
                    pos2(outer.right(), footer.top()),
                );
                // The sidebar sits on the darker background, and follows the corners of the
                // dialog on its side.
                let window = t.components.window;
                let radius = (window.radius - window.border_width).max(0.0) as u8;
                ui.painter().rect_filled(
                    tree,
                    egui::CornerRadius {
                        nw: radius,
                        sw: radius,
                        ne: 0,
                        se: 0,
                    },
                    t.frame,
                );
                ui.painter().vline(
                    tree.right(),
                    tree.top()..=tree.bottom(),
                    egui::Stroke::new(1.0_f32, t.separator),
                );
                ui::paint_text(
                    ui,
                    title,
                    title.left() + 16.0,
                    tr!("settings"),
                    t.text,
                    ui::semibold(13.5),
                );
                // The close button, in the corner of the page, beside its breadcrumb.
                let mut close_ui = child(
                    ui,
                    Rect::from_min_max(
                        pos2(outer.right() - 44.0, outer.top() + 12.0),
                        pos2(outer.right() - 8.0, outer.top() + 40.0),
                    ),
                );
                cancel |= ui::icon_button(&mut close_ui, "close", tr!("close")).clicked();
                ui.painter().hline(
                    footer.left()..=footer.right(),
                    footer.top(),
                    egui::Stroke::new(1.0_f32, t.separator),
                );
                let mut tree_ui = child(
                    ui,
                    Rect::from_min_max(
                        pos2(tree.left() + 8.0, title.bottom()),
                        pos2(tree.right() - 8.0, tree.bottom() - 10.0),
                    ),
                );
                self.settings_tree(&mut tree_ui, &t);
                let mut page_ui = child(ui, page.shrink2(vec2(20.0, 12.0)));
                self.settings_page_view(&mut page_ui, &t, &mut command, &mut builtin_command);
                let mut footer_ui = child(ui, footer.shrink2(vec2(16.0, 0.0)));
                footer_ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let modified = self.settings_draft != self.settings_original;
                    apply = ui
                        .add_enabled_ui(modified, |ui| ui::button(ui, tr!("apply")))
                        .inner
                        .clicked();
                    cancel |= ui::button(ui, tr!("cancel")).clicked();
                    ok = ui::primary_button(ui, tr!("ok")).clicked();
                });
            });
        // Escape cancels; Enter confirms unless a field takes it.
        let typing = ctx.egui_wants_keyboard_input();
        cancel |= ctx.input(|i| i.key_pressed(egui::Key::Escape)) || modal.should_close();
        let fresh = std::mem::take(&mut self.settings_fresh);
        ok |= !typing && !fresh && ctx.input(|i| i.key_pressed(egui::Key::Enter));
        if apply || ok {
            self.apply_settings(ctx);
        }
        if ok || cancel {
            self.show_settings = false;
        }
        if let Some((plugin, id)) = builtin_command {
            self.run_builtin_command(plugin, id);
        }
        if let Some(cmd) = command {
            self.show_settings = false;
            self.execute(&cmd);
        }
    }

    fn settings_tree(&mut self, ui: &mut egui::Ui, t: &Theme) {
        ui::search_field(ui, &mut self.settings_filter, "", ui.available_width());
        ui.add_space(8.0);
        let filter = self.settings_filter.trim().to_lowercase();
        // A page is shown when it matches, when its group matches, or when one of its pages does.
        let shown = |page: Page| {
            page.matches(&filter)
                || page.parent().is_some_and(|p| p.matches(&filter))
                || page.children().any(|c| c.matches(&filter))
        };
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut select = None;
        egui::ScrollArea::vertical()
            .id_salt("settings_tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (page, parent) in Page::TREE {
                    if !shown(page) {
                        continue;
                    }
                    let open_id = ui.make_persistent_id(("settings_group", parent.unwrap_or(page)));
                    // A page of a closed group is hidden, unless the search shows it.
                    if parent.is_some() {
                        let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(true);
                        if !open && filter.is_empty() && self.settings_page != page {
                            continue;
                        }
                    }
                    let depth = if parent.is_some() { 1.0 } else { 0.0 };
                    let (rect, response) = ui
                        .allocate_exact_size(vec2(ui.available_width(), TREE_ROW), Sense::click());
                    ui::paint_row(ui, rect, self.settings_page == page, response.hovered());
                    let x = rect.left() + 8.0 + depth * 18.0;
                    if page.is_group() {
                        let open = ui.data(|d| d.get_temp::<bool>(open_id)).unwrap_or(true);
                        let chevron = Rect::from_center_size(
                            pos2(x + 8.0, rect.center().y),
                            vec2(18.0, 18.0),
                        );
                        ui::paint_chevron(ui, chevron.center(), open || !filter.is_empty());
                        let toggled = response.clicked()
                            && response
                                .interact_pointer_pos()
                                .is_some_and(|p| chevron.contains(p));
                        if toggled {
                            ui.data_mut(|d| d.insert_temp(open_id, !open));
                        } else if response.clicked() {
                            select = Some(page);
                            ui.data_mut(|d| d.insert_temp(open_id, true));
                        }
                    } else if response.clicked() {
                        select = Some(page);
                    }
                    let modified = self
                        .settings_draft
                        .page_differs(&self.settings_original, page)
                        || page
                            .children()
                            .any(|c| self.settings_draft.page_differs(&self.settings_original, c));
                    let color = if page.matches(&filter) || filter.is_empty() {
                        t.text
                    } else {
                        t.text_secondary
                    };
                    // A modified page is in the link color, as IntelliJ marks it.
                    let color = if modified { t.link } else { color };
                    ui::paint_text(
                        ui,
                        rect,
                        x + 20.0,
                        page.title(),
                        color,
                        FontId::proportional(13.0),
                    );
                }
            });
        if let Some(page) = select {
            self.settings_page = page;
        }
    }

    fn settings_page_view(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        command: &mut Option<String>,
        builtin_command: &mut Option<(&'static str, &'static str)>,
    ) {
        let page = self.settings_page;
        // Breadcrumb, and the reset of a modified page on the right.
        ui.horizontal(|ui| {
            ui.set_min_height(28.0);
            // The close button of the dialog is at the end of this line.
            ui.set_max_width(ui.available_width() - 30.0);
            if let Some(parent) = page.parent() {
                if ui
                    .add(
                        egui::Label::new(
                            RichText::new(parent.title())
                                .font(ui::semibold(14.0))
                                .color(t.text_secondary),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    self.settings_page = parent;
                }
                ui.label(
                    RichText::new("›")
                        .font(ui::semibold(14.0))
                        .color(t.text_secondary),
                );
            }
            ui.label(RichText::new(page.title()).font(ui::semibold(14.0)));
            if self
                .settings_draft
                .page_differs(&self.settings_original, page)
            {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.link(tr!("reset")).clicked() {
                        let original = self.settings_original.clone();
                        self.settings_draft.reset_page(&original, page);
                    }
                });
            }
        });
        ui.add_space(10.0);
        if page == Page::Plugins {
            self.plugins_page(ui, *t, command);
            return;
        }
        egui::ScrollArea::vertical()
            .id_salt(("settings_page", page))
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                match page {
                    Page::AppearanceBehavior
                    | Page::Editor
                    | Page::Languages
                    | Page::Build
                    | Page::Tools => {
                        // A group lists its pages, as links.
                        for sub in page.children() {
                            if ui.link(sub.title()).clicked() {
                                self.settings_page = sub;
                            }
                            ui.add_space(4.0);
                        }
                    }
                    Page::Appearance => {
                        self.theme_options(ui, t);
                        // Kept in the project (`.atelier/config.json`), not in the draft: it
                        // shows at once.
                        form_row(ui, tr!("project_color_label"), |ui| {
                            let current = super::project_color(&self.root);
                            let mut chosen = None;
                            for color in super::PROJECT_COLORS {
                                let (rect, response) =
                                    ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                                ui.painter().rect_filled(rect, 5.0, color);
                                if color == current {
                                    ui.painter().rect_stroke(
                                        rect.expand(2.0),
                                        7.0,
                                        egui::Stroke::new(1.5_f32, t.text),
                                        egui::StrokeKind::Outside,
                                    );
                                }
                                if response
                                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    chosen = Some(Some(color));
                                }
                            }
                            ui.add_space(6.0);
                            let mut rgb = [current.r(), current.g(), current.b()];
                            if ui.color_edit_button_srgb(&mut rgb).changed() {
                                let [r, g, b] = rgb;
                                chosen = Some(Some(egui::Color32::from_rgb(r, g, b)));
                            }
                            if ui.link(tr!("project_color_auto")).clicked() {
                                chosen = Some(None);
                            }
                            if let Some(color) = chosen {
                                let color = color.map(|c| [c.r(), c.g(), c.b()]);
                                crate::atelier::set_color(&self.root, color);
                                super::forget_project_look(ui.ctx(), &self.root);
                            }
                        });
                        // `.atelier/icon.svg` or `icon.png`, in place of the initials.
                        let mut icon_change = None;
                        form_row(ui, tr!("project_icon_label"), |ui| {
                            let (badge, _) =
                                ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                            super::paint_project_badge(
                                ui,
                                &self.root,
                                &crate::project::display_name(&self.root),
                                badge,
                                5.0,
                                10.0,
                                super::project_color(&self.root),
                            );
                            ui.add_space(6.0);
                            if ui::button(ui, tr!("project_icon_choose")).clicked()
                                && let Some(picture) = rfd::FileDialog::new()
                                    .add_filter(
                                        tr!("project_icon_pictures"),
                                        &crate::atelier::ICON_SOURCES,
                                    )
                                    .set_directory(&self.root)
                                    .pick_file()
                            {
                                icon_change = Some(Some(picture));
                            }
                            if crate::atelier::icon(&self.root).is_some()
                                && ui.link(tr!("project_icon_remove")).clicked()
                            {
                                icon_change = Some(None);
                            }
                        });
                        if let Some(picture) = icon_change {
                            let result = crate::atelier::set_icon(&self.root, picture.as_deref());
                            super::forget_project_look(ui.ctx(), &self.root);
                            self.report(result);
                        }
                        group(ui, t, tr!("appearance.presentation_mode"));
                        form_row(ui, tr!("appearance.presentation_font_size"), |ui| {
                            ui.add(
                                egui::DragValue::new(
                                    &mut self.settings_draft.presentation_font_size,
                                )
                                .range(8.0..=72.0)
                                .speed(0.2)
                                .max_decimals(0),
                            );
                        });
                    }
                    Page::LanguageRegion => {
                        form_row(ui, tr!("language_label"), |ui| {
                            egui::ComboBox::from_id_salt("settings_language")
                                .width(220.0)
                                .selected_text(crate::i18n::name(&self.settings_draft.language))
                                .show_ui(ui, |ui| {
                                    for identifier in crate::i18n::identifiers() {
                                        ui.selectable_value(
                                            &mut self.settings_draft.language,
                                            identifier.to_string(),
                                            crate::i18n::name(identifier),
                                        );
                                    }
                                });
                        });
                        note(ui, t, tr!("language_interface_changes_as_soon"));
                    }
                    Page::Keymap => self.keymap_page(ui, t),
                    Page::EditorGeneral => {
                        group(ui, t, tr!("mouse_control"));
                        let mut wheel_zoom = !self.settings_draft.wheel_zoom_off;
                        if ui::checkbox(ui, &mut wheel_zoom, tr!("change_font_size_ctrl_mouse"))
                            .changed()
                        {
                            self.settings_draft.wheel_zoom_off = !wheel_zoom;
                        }
                        ui.add_space(8.0);
                        group(ui, t, tr!("code_display"));
                        let draft = &mut self.settings_draft;
                        for (off, label) in [
                            (&mut draft.inlay_hints_off, tr!("show_inlay_hints")),
                            (&mut draft.sticky_lines_off, tr!("show_sticky_lines")),
                            (&mut draft.breadcrumbs_off, tr!("show_breadcrumbs")),
                            (&mut draft.spellcheck_off, tr!("check_spelling")),
                            (&mut draft.spellcheck_names_off, tr!("check_spelling_names")),
                            (&mut draft.commit_check_off, tr!("check_before_commit")),
                            (&mut draft.remote_schemas_off, tr!("download_json_schemas")),
                        ] {
                            let mut on = !*off;
                            if ui::checkbox(ui, &mut on, label).changed() {
                                *off = !on;
                            }
                        }
                    }
                    Page::Fonts => self.fonts_page(ui, t),
                    Page::Sync => self.sync_page(ui, t),
                    Page::AiAssistant => {
                        crate::features::ai::settings::page::show(ui, &mut self.settings_draft.ai)
                    }
                    Page::LiveTemplates => self.templates_page(ui, t),
                    Page::Todo => crate::features::todo::patterns::settings_page(
                        ui,
                        &mut self.settings_draft.todo_patterns,
                    ),
                    Page::JavaScript => self.language_server_page(
                        ui,
                        t,
                        "js",
                        tr!("typescript_language_server_server_gives"),
                        ("javascript", "js.install", "js.restart"),
                        builtin_command,
                    ),
                    Page::Rust => self.language_server_page(
                        ui,
                        t,
                        "rs",
                        tr!("rust_analyzer_knows_types_traits"),
                        ("rust", "rust.install", "rust.restart"),
                        builtin_command,
                    ),
                    Page::RunTools => {
                        note(ui, t, tr!("cargo_python_java_node_tsx"));
                        ui.add_space(8.0);
                        egui::Grid::new("settings_run_tools")
                            .num_columns(3)
                            .spacing([28.0, 10.0])
                            .show(ui, |ui| {
                                ui.label(RichText::new(tr!("language_2")).color(t.text_secondary));
                                ui.label(RichText::new(tr!("command_f5")).color(t.text_secondary));
                                ui.label(RichText::new(tr!("status")).color(t.text_secondary));
                                ui.end_row();
                                for tool in &self.run_tools {
                                    ui.label(tool.language);
                                    ui.label(RichText::new(tool.command).monospace());
                                    if tool.found {
                                        ui.label(RichText::new(tr!("found_path")).color(t.success));
                                    } else {
                                        ui.label(RichText::new(tr!("not_found")).color(t.error));
                                    }
                                    ui.end_row();
                                }
                            });
                    }
                    Page::Plugins => {}
                }
            });
    }

    /// The keymap of the draft: per action its shortcuts, which a right click adds, removes or
    /// resets, as in IntelliJ. The shortcuts the keymap does not change are listed, dimmed.
    fn keymap_page(&mut self, ui: &mut egui::Ui, t: &Theme) {
        let state_id = ui.make_persistent_id("keymap_state");
        let mut state: KeymapState = ui.data(|d| d.get_temp(state_id)).unwrap_or_default();
        let entries = keymap::entries(self.settings_draft.keymap.keymap());
        let default_of = |id: &str| entries.iter().find(|e| e.id == id).map_or("", |e| e.keys);
        // Waiting for a combination: every key goes here, none to the fields or the IDE.
        if let Some(id) = state.capture.clone() {
            keymap::capture(ui.ctx());
            if let Some(combo) = take_combo(ui.ctx()) {
                state.capture = None;
                if let Some(combo) = combo {
                    let draft = &mut self.settings_draft.keymap;
                    let others: Vec<String> = keymap::conflicts(&entries, draft, &id, combo)
                        .into_iter()
                        .map(|e| e.id.clone())
                        .collect();
                    if others.is_empty() {
                        draft.add(&id, default_of(&id), combo);
                    } else {
                        state.conflict = Some((id, combo, others));
                    }
                }
            }
            ui.ctx().request_repaint();
        }
        let draft = &mut self.settings_draft.keymap;
        let mut chosen = None;
        form_row(ui, tr!("keymap_label"), |ui| {
            let current = draft.keymap().to_string();
            let name = keymap::KEYMAPS
                .iter()
                .find(|(id, _)| *id == current)
                .map_or(tr!("intellij_windows"), |(_, name)| name.get());
            egui::ComboBox::from_id_salt("settings_keymap")
                .width(220.0)
                .selected_text(name)
                .show_ui(ui, |ui| {
                    for (id, name) in keymap::KEYMAPS {
                        if ui.selectable_label(current == id, name.get()).clicked() {
                            chosen = Some(id);
                        }
                    }
                });
            ui.add_space(8.0);
            let modified = !draft.bindings.is_empty();
            if ui
                .add_enabled_ui(modified, |ui| ui::button(ui, tr!("keymap.reset_all")))
                .inner
                .clicked()
            {
                draft.reset_all();
                state.conflict = None;
            }
        });
        // Another keymap: its own changes come back, its defaults are listed from the next
        // frame.
        if let Some(id) = chosen {
            draft.choose(id);
            state.conflict = None;
            state.capture = None;
            ui.ctx().request_repaint();
        }
        note(ui, t, tr!("keymap.hint"));
        // Outside macOS, its Ctrl is Meta, a key the window is not told of.
        if draft.keymap() == keymap::INTELLIJ_MACOS && !cfg!(target_os = "macos") {
            note(ui, t, tr!("keymap.meta_note"));
        }
        ui.add_space(6.0);
        ui::search_field(ui, &mut state.filter, tr!("search_actions"), 320.0);
        ui.add_space(8.0);
        // A combination another action has: take it from it, give it to both, or leave it.
        if let Some((id, combo, others)) = state.conflict.clone() {
            let names: Vec<&str> = others
                .iter()
                .filter_map(|o| entries.iter().find(|e| e.id == *o))
                .map(|e| e.label.as_str())
                .collect();
            egui::Frame::new()
                .fill(t.hover)
                .stroke(egui::Stroke::new(1.0_f32, t.warning))
                .corner_radius(t.components.control.radius)
                .inner_margin(8)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let text = trf!(
                        "keymap.conflict",
                        keys = combo.display(),
                        actions = names.join(", ")
                    );
                    ui.add(egui::Label::new(RichText::new(text).color(t.text)).wrap());
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui::primary_button(ui, tr!("keymap.remove_other")).clicked() {
                            for other in &others {
                                draft.remove(other, default_of(other), combo);
                            }
                            draft.add(&id, default_of(&id), combo);
                            state.conflict = None;
                        }
                        if ui::button(ui, tr!("keymap.keep_both")).clicked() {
                            draft.add(&id, default_of(&id), combo);
                            state.conflict = None;
                        }
                        if ui::button(ui, tr!("cancel")).clicked() {
                            state.conflict = None;
                        }
                    });
                });
            ui.add_space(8.0);
        }
        let wanted = state.filter.trim().to_lowercase();
        let shown = |action: &str, keys: &[String]| {
            wanted.is_empty()
                || action.to_lowercase().contains(&wanted)
                || keys.iter().any(|k| k.to_lowercase().contains(&wanted))
        };
        let mut change = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        for entry in &entries {
            let combos = draft.effective(&entry.id, entry.keys);
            // Found by its shortcut as shown, and as written in English.
            let mut texts: Vec<String> = combos.iter().map(|c| c.display()).collect();
            let english: Vec<String> = combos.iter().map(Combo::to_string).collect();
            if !shown(&entry.label, &[texts.clone(), english].concat()) {
                continue;
            }
            let waiting = state.capture.as_deref() == Some(entry.id.as_str());
            if waiting {
                texts = vec![tr!("keymap.press_keys").to_string()];
            }
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), TREE_ROW), Sense::click());
            ui::paint_row(ui, rect, waiting, response.hovered());
            // A changed action is in the link color, as IntelliJ marks it.
            let color = if draft.is_modified(&entry.id) {
                t.link
            } else {
                t.text
            };
            ui::paint_text(
                ui,
                rect,
                rect.left() + 10.0,
                &entry.label,
                color,
                FontId::proportional(13.0),
            );
            paint_keys(ui, t, rect, &texts);
            if response.double_clicked() {
                change = Some(KeymapChange::Capture(entry.id.clone()));
            }
            response.context_menu(|ui| {
                ui::menu_begin(ui);
                if ui::menu_item(ui, Some("add"), tr!("keymap.add_shortcut"), None, false).clicked()
                {
                    change = Some(KeymapChange::Capture(entry.id.clone()));
                }
                for combo in &combos {
                    let label = trf!("keymap.remove_shortcut", keys = combo.display());
                    if ui::menu_item(ui, None, &label, None, false).clicked() {
                        change = Some(KeymapChange::Remove(entry.id.clone(), *combo));
                    }
                }
                if draft.is_modified(&entry.id)
                    && ui::menu_item(ui, None, tr!("keymap.reset_shortcuts"), None, false).clicked()
                {
                    change = Some(KeymapChange::Reset(entry.id.clone()));
                }
            });
        }
        match change {
            Some(KeymapChange::Capture(id)) => {
                state.capture = Some(id);
                state.conflict = None;
            }
            Some(KeymapChange::Remove(id, combo)) => draft.remove(&id, default_of(&id), combo),
            Some(KeymapChange::Reset(id)) => draft.reset(&id),
            None => {}
        }
        // What the keymap does not change: the editor's own keys, and the shortcuts of the
        // commands of plugins that have no action in it.
        let mut fixed: Vec<(String, String)> = SHORTCUTS
            .iter()
            .map(|(keys, action)| (action.get().to_string(), keys.get().to_string()))
            .collect();
        for plugin in &self.builtins {
            for command in plugin.commands() {
                if keymap::command_action(plugin.id(), command.id).is_none()
                    && let Some((label, keys)) = command.label.split_once("  ")
                    && !fixed.iter().any(|(_, k)| k == keys.trim())
                {
                    fixed.push((label.to_string(), keys.trim().to_string()));
                }
            }
        }
        for (action, keys) in fixed {
            if !shown(&action, std::slice::from_ref(&keys)) {
                continue;
            }
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), TREE_ROW), Sense::hover());
            ui::paint_row(ui, rect, false, response.hovered());
            ui::paint_text(
                ui,
                rect,
                rect.left() + 10.0,
                &action,
                t.text_secondary,
                FontId::proportional(13.0),
            );
            paint_keys(ui, t, rect, &[keys]);
            response.on_hover_text(tr!("keymap.fixed"));
        }
        ui.data_mut(|d| d.insert_temp(state_id, state));
    }

    #[allow(clippy::too_many_arguments)]
    fn language_server_page(
        &mut self,
        ui: &mut egui::Ui,
        t: &Theme,
        language: &str,
        about: &str,
        (plugin, install, restart): (&'static str, &'static str, &'static str),
        builtin_command: &mut Option<(&'static str, &'static str)>,
    ) {
        note(ui, t, about);
        ui.add_space(10.0);
        let status = self.languages.status(language);
        form_row(ui, tr!("server"), |ui| {
            let shown = if status.is_empty() {
                tr!("not_started_yet_starts_first").to_string()
            } else {
                status
            };
            ui.label(RichText::new(shown).color(t.text_secondary));
        });
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(LABEL_WIDTH);
            if ui::button(ui, tr!("install_server")).clicked() {
                *builtin_command = Some((plugin, install));
            }
            if ui::button(ui, tr!("restart_server")).clicked() {
                *builtin_command = Some((plugin, restart));
            }
        });
    }
}

/// What Settings > Keymap is doing besides showing the actions.
#[derive(Clone, Default)]
struct KeymapState {
    filter: String,
    /// The action waiting for a combination of keys.
    capture: Option<String>,
    /// A combination other actions have: the action it goes to, and the others.
    conflict: Option<(String, Combo, Vec<String>)>,
}

/// What a click on an action of the keymap asks.
enum KeymapChange {
    Capture(String),
    Remove(String, Combo),
    Reset(String),
}

/// Takes the keys pressed while Settings > Keymap waits for a combination: the first one with
/// its modifiers, `Some(None)` for Escape, which cancels. The others, and the text typed, are
/// dropped.
fn take_combo(ctx: &egui::Context) -> Option<Option<Combo>> {
    ctx.input_mut(|i| {
        let mut taken = None;
        i.events.retain(|event| match event {
            egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => {
                if *pressed && taken.is_none() {
                    if *key == egui::Key::Escape && modifiers.is_none() {
                        taken = Some(None);
                    } else if let Some(combo) = Combo::of(*key, *modifiers) {
                        taken = Some(Some(combo));
                    }
                }
                false
            }
            egui::Event::Text(_) | egui::Event::Copy | egui::Event::Cut | egui::Event::Paste(_) => {
                false
            }
            _ => true,
        });
        taken
    })
}

/// The shortcuts of a row of the keymap, right-aligned, each as a key.
fn paint_keys(ui: &egui::Ui, t: &Theme, rect: Rect, keys: &[String]) {
    let mut right = rect.right() - 10.0;
    for keys in keys.iter().rev() {
        let galley =
            ui.painter()
                .layout_no_wrap(keys.clone(), FontId::proportional(11.5), t.text_secondary);
        let key = Rect::from_min_size(
            pos2(
                right - galley.size().x - 12.0,
                rect.center().y - galley.size().y / 2.0 - 3.0,
            ),
            galley.size() + vec2(12.0, 6.0),
        );
        ui.painter().rect(
            key,
            t.components.control.radius,
            t.hover,
            egui::Stroke::new(1.0_f32, t.border),
            egui::StrokeKind::Inside,
        );
        ui.painter()
            .galley(key.min + vec2(6.0, 3.0), galley, t.text_secondary);
        right = key.left() - 6.0;
    }
}
