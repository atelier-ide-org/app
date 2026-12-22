//! View > Appearance, as in IntelliJ: full screen, distraction-free mode, Zen mode (both at
//! once) and presentation mode.
//!
//! One state, [`Appearance`], that the title bar, the stripes, the status bar, the tabs and the
//! editor read. Entering a mode puts the tool windows away; leaving it (the same action again,
//! or Escape) puts back the layout it found, the font and the zoom of presentation mode too.
//! A mode is not kept when the IDE quits, as in IntelliJ.

use super::{Ide, ToolWindow};
use crate::i18n::Text;
use eframe::egui::{self, Stroke, StrokeKind, pos2, vec2};
use std::time::{Duration, Instant};

/// The size of the code in presentation mode when Settings has none, in points.
pub(super) const PRESENTATION_FONT_SIZE: f32 = 24.0;
/// How much larger the interface is in presentation mode.
pub(super) const PRESENTATION_ZOOM: f32 = 1.25;
/// The width of the column of text in distraction-free mode, in characters: the right margin
/// of IntelliJ.
pub(super) const COLUMN_CHARS: f32 = 120.0;
/// How long the hint "Press Esc to exit" shows.
const HINT_FOR: Duration = Duration::from_secs(3);

/// What the window shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Mode {
    /// Everything.
    #[default]
    Normal,
    /// The editor alone, its text in a centered column, without tabs, gutter icons,
    /// breadcrumbs, tool windows, title bar or status bar.
    DistractionFree,
    /// Distraction-free mode, full screen.
    Zen,
    /// The editor alone, full screen, its font and the interface larger.
    Presentation,
}

impl Mode {
    /// The window goes full screen in this mode.
    fn full_screen(self) -> bool {
        matches!(self, Mode::Zen | Mode::Presentation)
    }
}

/// An action of View > Appearance.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Toggle {
    FullScreen,
    Mode(Mode),
}

/// The actions of View > Appearance, for the menu, Find Action and the keymap:
/// (action, action of the keymap, name in Find Action, menu entry to enter, menu entry to exit).
pub(super) const ACTIONS: [(Toggle, &str, Text, Text, Text); 4] = [
    (
        Toggle::Mode(Mode::Presentation),
        "view.presentation_mode",
        Text("appearance.toggle_presentation"),
        Text("appearance.enter_presentation"),
        Text("appearance.exit_presentation"),
    ),
    (
        Toggle::Mode(Mode::DistractionFree),
        "view.distraction_free_mode",
        Text("appearance.toggle_distraction_free"),
        Text("appearance.enter_distraction_free"),
        Text("appearance.exit_distraction_free"),
    ),
    (
        Toggle::Mode(Mode::Zen),
        "view.zen_mode",
        Text("appearance.toggle_zen"),
        Text("appearance.enter_zen"),
        Text("appearance.exit_zen"),
    ),
    (
        Toggle::FullScreen,
        "view.full_screen",
        Text("appearance.toggle_full_screen"),
        Text("appearance.enter_full_screen"),
        Text("appearance.exit_full_screen"),
    ),
];

/// The tool windows as they were before a mode, to put them back.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    show_project: bool,
    show_terminal: bool,
    show_notifications: bool,
    left_tool: Option<&'static ToolWindow>,
    right_tool: Option<&'static ToolWindow>,
    bottom_tool: Option<&'static ToolWindow>,
    focus: Option<&'static str>,
}

/// The state of View > Appearance.
#[derive(Default)]
pub(super) struct Appearance {
    pub(super) mode: Mode,
    /// The window is full screen, as the IDE asked it last.
    pub(super) full_screen: bool,
    /// Whether it was before a mode that makes it full screen.
    full_screen_before: bool,
    /// The tool windows before the mode.
    layout: Option<Layout>,
    /// The zoom of the interface before presentation mode.
    zoom_before: Option<f32>,
    /// The size of the code in presentation mode; Ctrl + wheel changes it until the mode ends.
    pub(super) presentation_size: f32,
    /// When the mode began, for the hint "Press Esc to exit".
    hint: Option<Instant>,
    /// Something used Escape this frame before the editor could: a dialog, a popup, a field.
    escape_taken: bool,
    /// The editor left this frame's Escape unused.
    pub(super) editor_escape: bool,
}

/// The size of the code in the editor, `normal` out of presentation mode.
pub(super) fn font_size(appearance: &Appearance, normal: f32) -> f32 {
    if appearance.mode == Mode::Presentation {
        // The interface is zoomed: the code is the size chosen, not larger still.
        appearance.presentation_size / PRESENTATION_ZOOM
    } else {
        normal
    }
}

impl Ide {
    /// The title bar, the stripes, the status bar and the tabs are hidden.
    pub(super) fn chrome_hidden(&self) -> bool {
        self.appearance.mode != Mode::Normal
    }

    /// The text of the editor is a column in the middle, without gutter icons nor breadcrumbs.
    pub(super) fn distraction_free(&self) -> bool {
        matches!(self.appearance.mode, Mode::DistractionFree | Mode::Zen)
    }

    /// The size of the code in the editor: the one of presentation mode while it is on.
    pub(super) fn editor_font_size(&self) -> f32 {
        font_size(&self.appearance, self.settings.font_size)
    }

    /// The size of the code in presentation mode from Settings.
    pub(super) fn presentation_font_size(&self) -> f32 {
        match self.settings.presentation_font_size {
            size if size >= 8.0 => size,
            _ => PRESENTATION_FONT_SIZE,
        }
    }

    /// Runs an action of View > Appearance.
    pub(super) fn toggle_appearance(&mut self, ctx: &egui::Context, toggle: Toggle) {
        match toggle {
            Toggle::FullScreen => self.toggle_full_screen(ctx),
            Toggle::Mode(mode) if self.appearance.mode == mode => {
                self.set_mode(ctx, Mode::Normal);
            }
            Toggle::Mode(mode) => self.set_mode(ctx, mode),
        }
    }

    /// Whether an action of View > Appearance is on now.
    pub(super) fn appearance_on(&self, toggle: Toggle) -> bool {
        match toggle {
            Toggle::FullScreen => self.appearance.full_screen,
            Toggle::Mode(mode) => self.appearance.mode == mode,
        }
    }

    pub(super) fn toggle_full_screen(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| {
            i.viewport()
                .fullscreen
                .unwrap_or(self.appearance.full_screen)
        });
        self.set_full_screen(ctx, !now);
    }

    fn set_full_screen(&mut self, ctx: &egui::Context, on: bool) {
        self.appearance.full_screen = on;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on));
    }

    /// Leaves the mode the window is in, then enters `mode`.
    pub(super) fn set_mode(&mut self, ctx: &egui::Context, mode: Mode) {
        let old = self.appearance.mode;
        if old == mode {
            return;
        }
        if old != Mode::Normal {
            if let Some(layout) = self.appearance.layout.take() {
                self.restore_layout(layout);
            }
            if let Some(zoom) = self.appearance.zoom_before.take() {
                ctx.set_zoom_factor(zoom);
            }
            if old.full_screen() {
                self.set_full_screen(ctx, self.appearance.full_screen_before);
            }
        }
        self.appearance.mode = mode;
        self.appearance.hint = None;
        if mode == Mode::Normal {
            return;
        }
        self.appearance.layout = Some(self.take_layout());
        if mode.full_screen() {
            self.appearance.full_screen_before = self.appearance.full_screen;
            self.set_full_screen(ctx, true);
        }
        if mode == Mode::Presentation {
            let zoom = ctx.zoom_factor();
            self.appearance.zoom_before = Some(zoom);
            ctx.set_zoom_factor(zoom * PRESENTATION_ZOOM);
            self.appearance.presentation_size = self.presentation_font_size();
        }
        self.main_menu_open = false;
        self.appearance.hint = Some(Instant::now());
    }

    /// Notes the tool windows that are open and closes them.
    fn take_layout(&mut self) -> Layout {
        let layout = Layout {
            show_project: self.show_project,
            show_terminal: self.show_terminal,
            show_notifications: self.show_notifications,
            left_tool: self.left_tool,
            right_tool: self.right_tool,
            bottom_tool: self.bottom_tool,
            focus: self.focus,
        };
        self.show_project = false;
        self.show_terminal = false;
        self.show_notifications = false;
        self.left_tool = None;
        self.right_tool = None;
        self.bottom_tool = None;
        self.focus = None;
        layout
    }

    /// Puts back the tool windows as they were: those opened meanwhile close. Their sizes are
    /// egui's, kept by the name of their panel all along.
    fn restore_layout(&mut self, layout: Layout) {
        self.show_project = layout.show_project;
        self.show_terminal = layout.show_terminal;
        self.show_notifications = layout.show_notifications;
        self.left_tool = layout.left_tool;
        self.right_tool = layout.right_tool;
        self.bottom_tool = layout.bottom_tool;
        self.focus = layout.focus;
    }

    /// At the start of a frame: whether something other than the editor will take an Escape
    /// pressed now (a dialog, a popup, the find bar, a field).
    pub(super) fn note_escape_owner(&mut self, ctx: &egui::Context) {
        self.appearance.editor_escape = false;
        self.appearance.escape_taken = self.pending.is_some()
            || self.project_choice.is_some()
            || self.show_palette
            || self.show_settings
            || self.show_projects
            || self.main_menu_open
            || self.find.open
            || egui::Popup::is_any_open(ctx);
    }

    /// At the end of a frame: Escape leaves the mode when nothing else had a use for it.
    pub(super) fn leave_mode_on_escape(&mut self, ctx: &egui::Context) {
        let editor = std::mem::take(&mut self.appearance.editor_escape);
        if self.appearance.mode == Mode::Normal || self.appearance.escape_taken {
            return;
        }
        let escape = ctx.input(|i| i.modifiers.is_none() && i.key_pressed(egui::Key::Escape));
        // Pressed in the editor with nothing selected, or with no widget focused.
        let free = editor || ctx.memory(|m| m.focused().is_none());
        if escape && free {
            self.set_mode(ctx, Mode::Normal);
        }
    }

    /// Over the editor for a few seconds after a mode began: how to leave it.
    pub(super) fn appearance_hint(&mut self, ctx: &egui::Context) {
        let Some(at) = self.appearance.hint else {
            return;
        };
        if at.elapsed() >= HINT_FOR || self.appearance.mode == Mode::Normal {
            self.appearance.hint = None;
            return;
        }
        let t = self.theme(ctx);
        let painter = ctx.layer_painter(egui::LayerId::new(
            egui::Order::Tooltip,
            egui::Id::unique("appearance_hint"),
        ));
        let galley = painter.layout_no_wrap(
            tr!("appearance.exit_hint").to_string(),
            crate::ui::semibold(14.0),
            t.text,
        );
        let screen = ctx.content_rect();
        let size = galley.size() + vec2(32.0, 18.0);
        let rect = egui::Rect::from_min_size(
            pos2(screen.center().x - size.x / 2.0, screen.top() + 24.0),
            size,
        );
        painter.rect(
            rect,
            t.components.card.radius,
            t.popup,
            Stroke::new(1.0_f32, t.border),
            StrokeKind::Inside,
        );
        painter.galley(rect.min + vec2(16.0, 9.0), galley, t.text);
        ctx.request_repaint_after(HINT_FOR.saturating_sub(at.elapsed()));
    }
}

#[cfg(test)]
#[path = "../../test/app/appearance/tests.rs"]
mod tests;
