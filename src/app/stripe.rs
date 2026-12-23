//! The stripes: the buttons of the tool windows, on the left and on the right of the window, each
//! with a group at its top and one at its bottom. The user arranges them: a button is dragged to
//! another place or another group, moved or hidden from its menu, and shown again from the menu
//! of the stripe. A tool window opens where its button is: at the top of the left stripe on the
//! left, at the top of the right one on the right, at the bottom of either at the bottom.
//!
//! A side shows one tool window at a time. The windows of the IDE itself (the project, the
//! terminal, the notifications) move like those of the plugins.

use super::{Ide, NOTIFICATIONS_TOOL, PROJECT_TOOL, STRIPE_WIDTH, TERMINAL_TOOL};
use crate::{
    plugins::builtin::{Dock, ToolWindow},
    ui,
};
use eframe::egui::{self, Color32, Margin, Rect, Sense, Stroke, vec2};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A group of buttons.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Slot {
    LeftTop,
    LeftBottom,
    RightTop,
    RightBottom,
}

impl Slot {
    const ALL: [Slot; 4] = [
        Slot::LeftTop,
        Slot::LeftBottom,
        Slot::RightTop,
        Slot::RightBottom,
    ];

    /// Where the tool windows of the group open.
    fn dock(self) -> Dock {
        match self {
            Slot::LeftTop => Dock::Left,
            Slot::RightTop => Dock::Right,
            Slot::LeftBottom | Slot::RightBottom => Dock::Bottom,
        }
    }

    /// Where the button of a tool window is until the user moves it.
    fn of(dock: Dock) -> Slot {
        match dock {
            Dock::Left => Slot::LeftTop,
            Dock::Right => Slot::RightTop,
            Dock::Bottom => Slot::LeftBottom,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Slot::LeftTop => tr!("stripe_left_top"),
            Slot::LeftBottom => tr!("stripe_left_bottom"),
            Slot::RightTop => tr!("stripe_right_top"),
            Slot::RightBottom => tr!("stripe_right_bottom"),
        }
    }
}

/// What the user chose for the button of a tool window.
#[derive(Clone, Copy, PartialEq, Debug, Deserialize, Serialize)]
pub(super) struct Placed {
    slot: Slot,
    #[serde(default)]
    hidden: bool,
    /// Its place in the group: the lowest first.
    #[serde(default)]
    rank: u32,
}

/// The buttons the user arranged, by the id of their tool window; the others are where their
/// plugin puts them.
pub(super) type Layout = BTreeMap<String, Placed>;

/// The tool windows the IDE draws itself. Each is wanted or not (`show_project`…), and shows
/// while no window of a plugin is open on its side: the first that is wanted, in this order.
static OWN: [&ToolWindow; 3] = [&PROJECT_TOOL, &TERMINAL_TOOL, &NOTIFICATIONS_TOOL];

/// What was asked of a button.
enum Action {
    Toggle,
    Move(Slot),
    Hide,
}

/// Where a dragged button would land.
struct Target {
    slot: Slot,
    /// Among the buttons of the group, the dragged one left out.
    index: usize,
    /// The line that shows the place.
    line: (std::ops::RangeInclusive<f32>, f32),
}

impl Ide {
    /// The button of `tool` as it is now: what the user chose, else what its plugin gives.
    fn placed(&self, tool: &ToolWindow) -> Placed {
        (self.settings.stripes.get(tool.id).copied()).unwrap_or_else(|| Placed {
            slot: Slot::of(tool.dock),
            hidden: false,
            rank: (self.all_tools().iter().position(|t| t.id == tool.id)).unwrap_or(0) as u32,
        })
    }

    /// Where `tool` opens: where its button is.
    pub(super) fn dock_of(&self, tool: &ToolWindow) -> Dock {
        (self.settings.stripes.get(tool.id)).map_or(tool.dock, |placed| placed.slot.dock())
    }

    /// The window of a plugin open on a side.
    fn plugin_tool(&mut self, dock: Dock) -> &mut Option<&'static ToolWindow> {
        match dock {
            Dock::Left => &mut self.left_tool,
            Dock::Right => &mut self.right_tool,
            Dock::Bottom => &mut self.bottom_tool,
        }
    }

    /// Whether a window of the IDE itself is wanted.
    fn wanted(&mut self, id: &str) -> &mut bool {
        match id {
            "project" => &mut self.show_project,
            "terminal" => &mut self.show_terminal,
            _ => &mut self.show_notifications,
        }
    }

    /// The tool window a side shows: the one of a plugin open there, else the first window of
    /// the IDE that is wanted there.
    pub(super) fn dock_content(&self, dock: Dock) -> Option<&'static ToolWindow> {
        let plugin = match dock {
            Dock::Left => self.left_tool,
            Dock::Right => self.right_tool,
            Dock::Bottom => self.bottom_tool,
        };
        plugin.or_else(|| {
            let wanted = [
                self.show_project,
                self.show_terminal,
                self.show_notifications,
            ];
            (OWN.iter().zip(wanted))
                .find(|(tool, wanted)| *wanted && self.dock_of(tool) == dock)
                .map(|(tool, _)| *tool)
        })
    }

    /// Shows a tool window on its side, in place of the one that is there. The project comes
    /// back when the window of a plugin that took its side closes; the terminal and the
    /// notifications are closed by it, as any window is by one of the IDE.
    pub(super) fn show_tool(&mut self, tool: &'static ToolWindow) {
        let dock = self.dock_of(tool);
        let own = OWN.iter().any(|own| own.id == tool.id);
        for other in OWN {
            if other.id != tool.id && self.dock_of(other) == dock && (own || other.id != "project")
            {
                *self.wanted(other.id) = false;
            }
        }
        if own {
            *self.wanted(tool.id) = true;
            *self.plugin_tool(dock) = None;
        } else {
            *self.plugin_tool(dock) = Some(tool);
        }
    }

    /// The side of the window that shows tool windows, with the one it shows now.
    pub(super) fn dock_panel(&mut self, ui: &mut egui::Ui, dock: Dock) {
        let Some(tool) = self.dock_content(dock) else {
            return;
        };
        let ctx = &ui.ctx().clone();
        // The names the panels always had: the width the user gave each is kept under them.
        let panel = match (dock, tool.id) {
            (Dock::Left, "project") => egui::Panel::left("project").default_size(300.0),
            (Dock::Left, _) => egui::Panel::left("tool_left").default_size(340.0),
            (Dock::Right, "notifications") => {
                egui::Panel::right("notifications").default_size(340.0)
            }
            (Dock::Right, _) => egui::Panel::right("tool_right").default_size(340.0),
            (Dock::Bottom, _) => egui::Panel::bottom("tool_bottom").default_size(300.0),
        };
        let range = if dock == Dock::Bottom {
            140.0..=820.0
        } else {
            180.0..=760.0
        };
        let response = panel
            .size_range(range)
            .resizable(true)
            .frame(self.island(ctx))
            .show_separator_line(false)
            .show(ui, |ui| match tool.id {
                "project" => self.project_panel(ui),
                "terminal" => self.terminal_panel(ui),
                "notifications" => self.notifications_panel(ui),
                _ => self.tool_panel(ui, tool),
            });
        self.panel_focus(Some(tool.id), response.response.rect);
    }

    /// The buttons of a group, in their order.
    fn slot_tools(&self, slot: Slot) -> Vec<&'static ToolWindow> {
        let mut tools: Vec<(u32, &'static ToolWindow)> = (self.all_tools().into_iter())
            .filter_map(|tool| {
                let placed = self.placed(tool);
                (placed.slot == slot && !placed.hidden).then_some((placed.rank, tool))
            })
            .collect();
        tools.sort_by_key(|(rank, _)| *rank);
        tools.into_iter().map(|(_, tool)| tool).collect()
    }

    /// Changes the arrangement. The tool windows that are open are closed before and opened
    /// again after: one whose button changed sides opens on its new side.
    fn rearrange(&mut self, change: impl FnOnce(&mut Self)) {
        let focus = self.focus;
        let open: Vec<&'static ToolWindow> = (self.all_tools().into_iter())
            .filter(|tool| self.tool_visible(tool))
            .collect();
        for tool in &open {
            self.toggle_tool(tool);
        }
        change(self);
        for tool in open {
            self.open_tool(tool);
        }
        self.focus = focus;
    }

    /// Puts the button of `tool` in a group, before the button that is at `index` there.
    fn place(&mut self, tool: &'static ToolWindow, slot: Slot, index: usize) {
        self.rearrange(|ide| {
            let mut order: Vec<&'static ToolWindow> = ide.slot_tools(slot);
            order.retain(|other| other.id != tool.id);
            order.insert(index.min(order.len()), tool);
            for (rank, other) in order.into_iter().enumerate() {
                let placed = Placed {
                    slot,
                    hidden: false,
                    rank: rank as u32,
                };
                ide.settings.stripes.insert(other.id.to_string(), placed);
            }
        });
    }

    fn set_hidden(&mut self, tool: &'static ToolWindow, hidden: bool) {
        let placed = Placed {
            hidden,
            ..self.placed(tool)
        };
        self.settings.stripes.insert(tool.id.to_string(), placed);
    }

    pub(super) fn stripe(&mut self, ui: &mut egui::Ui, side: Dock) {
        let right = side == Dock::Right;
        // No stripes in the modes of View > Appearance.
        if self.chrome_hidden() {
            self.stripe_areas[usize::from(right)] = None;
            return;
        }
        let panel = if right {
            egui::Panel::right("stripe_right")
        } else {
            egui::Panel::left("stripe_left")
        };
        panel
            .exact_size(STRIPE_WIDTH)
            .resizable(false)
            .frame(egui::Frame::new().inner_margin(Margin::symmetric(5, 6)))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui::over_backdrop(ui);
                let area = ui.max_rect().expand2(vec2(5.0, 6.0));
                self.stripe_areas[usize::from(right)] = Some(area);
                // Under the buttons, which are added after it: the menu of the stripe itself.
                let stripe = ui.interact(area, ui.scope_id().with("stripe"), Sense::click());
                ui.spacing_mut().item_spacing.y = 6.0;
                let (top, bottom) = if right {
                    (Slot::RightTop, Slot::RightBottom)
                } else {
                    (Slot::LeftTop, Slot::LeftBottom)
                };
                let mut actions = Vec::new();
                for tool in self.slot_tools(top) {
                    if let Some(action) = self.stripe_button(ui, tool, top) {
                        actions.push((tool, action));
                    }
                }
                ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                    ui.add_space(2.0);
                    for tool in self.slot_tools(bottom).into_iter().rev() {
                        if let Some(action) = self.stripe_button(ui, tool, bottom) {
                            actions.push((tool, action));
                        }
                    }
                });
                stripe.context_menu(|ui| self.stripe_menu(ui));
                for (tool, action) in actions {
                    match action {
                        Action::Toggle => self.toggle_tool(tool),
                        Action::Move(slot) => self.place(tool, slot, usize::MAX),
                        Action::Hide => self.set_hidden(tool, true),
                    }
                }
            });
    }

    fn stripe_button(
        &mut self,
        ui: &mut egui::Ui,
        tool: &'static ToolWindow,
        slot: Slot,
    ) -> Option<Action> {
        let t = self.theme(ui.ctx());
        let open = self.tool_visible(tool);
        let focused = open && self.focus == Some(tool.id);
        let (rect, response) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click_and_drag());
        self.stripe_rects.push((slot, tool.id, rect));
        let dragged = self.stripe_drag.is_some_and(|d| d.id == tool.id);
        let fill = if focused {
            t.accent
        } else if open {
            ui::flat_fills(ui).open
        } else if response.hovered() && self.stripe_drag.is_none() {
            ui::flat_fills(ui).hover
        } else {
            Color32::TRANSPARENT
        };
        ui.painter()
            .rect_filled(rect, t.components.tool_button.radius, fill);
        let image = if focused {
            egui::Image::new(ui::icon_on_accent(tool.icon))
        } else {
            egui::Image::new(ui::icon_source(tool.icon, t.dark))
        };
        // The button being dragged stays in its place, faded, until it is dropped.
        let image = if dragged {
            image.tint(Color32::from_white_alpha(70))
        } else {
            image
        };
        image.paint_at(ui, Rect::from_center_size(rect.center(), vec2(20.0, 20.0)));
        let keys = crate::keymap::tool_shortcut(tool);
        let tooltip = if keys.is_empty() {
            tool.title.get().to_string()
        } else {
            format!("{}  {keys}", tool.title.get())
        };
        if response.drag_started_by(egui::PointerButton::Primary) {
            self.stripe_drag = Some(tool);
        }
        let mut action = response.clicked().then_some(Action::Toggle);
        let response = if self.stripe_drag.is_none() {
            response.on_hover_text(tooltip)
        } else {
            response
        };
        response.context_menu(|ui| {
            ui::menu_begin(ui);
            ui::menu_title(ui, tr!("stripe_move_to"));
            for other in Slot::ALL {
                if other != slot && ui::menu_item(ui, None, other.label(), None, false).clicked() {
                    action = Some(Action::Move(other));
                    ui.close();
                }
            }
            ui::menu_separator(ui);
            if ui::menu_item(ui, None, tr!("stripe_hide"), None, false).clicked() {
                action = Some(Action::Hide);
                ui.close();
            }
        });
        action
    }

    /// The menu of a stripe: which buttons are shown, and the arrangement of the plugins again.
    fn stripe_menu(&mut self, ui: &mut egui::Ui) {
        ui::menu_begin(ui);
        ui::menu_title(ui, tr!("stripe_buttons"));
        for tool in self.all_tools() {
            let shown = !self.placed(tool).hidden;
            ui.horizontal(|ui| {
                ui.add_space(10.0);
                if ui::check_state(ui, Some(shown), tool.title.get()).clicked() {
                    self.set_hidden(tool, shown);
                }
            });
        }
        ui::menu_separator(ui);
        if ui::menu_item(ui, None, tr!("stripe_reset"), None, false).clicked() {
            self.rearrange(|ide| ide.settings.stripes.clear());
            ui.close();
        }
    }

    /// The button being dragged follows the pointer, a line shows where it would go, and it
    /// goes there when it is dropped. After the two stripes: the places of their buttons are
    /// those of this frame.
    pub(super) fn stripe_drag_ui(&mut self, ctx: &egui::Context) {
        let rects = std::mem::take(&mut self.stripe_rects);
        let Some(tool) = self.stripe_drag else {
            return;
        };
        let t = self.theme(ctx);
        let pointer = ctx.pointer_latest_pos();
        let target = pointer.and_then(|at| self.stripe_target(tool, at, &rects));
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        if let Some(at) = pointer {
            egui::Area::new(egui::Id::unique("stripe_drag"))
                .order(egui::Order::Tooltip)
                .interactable(false)
                .fixed_pos(at - vec2(10.0, 10.0))
                .show(ctx, |ui| {
                    ui.add(
                        egui::Image::new(ui::icon_source(tool.icon, t.dark))
                            .fit_to_exact_size(vec2(20.0, 20.0)),
                    );
                });
        }
        if let Some(target) = &target {
            let layer =
                egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("stripe_drop"));
            let (across, y) = target.line.clone();
            ctx.layer_painter(layer)
                .hline(across, y, Stroke::new(2.0_f32, t.accent));
        }
        if !ctx.input(|i| i.pointer.primary_down()) {
            self.stripe_drag = None;
            if let Some(target) = target {
                self.place(tool, target.slot, target.index);
            }
        }
    }

    /// The group and the place the pointer is over, among `rects`, the buttons of this frame.
    fn stripe_target(
        &self,
        tool: &ToolWindow,
        at: egui::Pos2,
        rects: &[(Slot, &'static str, Rect)],
    ) -> Option<Target> {
        // A little wider than the stripe: the button need not be dropped exactly on it.
        let right = (self.stripe_areas.iter())
            .position(|area| area.is_some_and(|area| area.expand2(vec2(24.0, 0.0)).contains(at)))?;
        let area = self.stripe_areas[right]?;
        let (top, bottom) = if right == 1 {
            (Slot::RightTop, Slot::RightBottom)
        } else {
            (Slot::LeftTop, Slot::LeftBottom)
        };
        let of = |slot: Slot| -> Vec<Rect> {
            let mut found: Vec<Rect> = (rects.iter())
                .filter(|(s, id, _)| *s == slot && *id != tool.id)
                .map(|(_, _, rect)| *rect)
                .collect();
            found.sort_by(|a, b| a.top().total_cmp(&b.top()));
            found
        };
        let (above, below) = (of(top), of(bottom));
        // Between the two groups, the nearest one takes the button.
        let top_end = above.last().map_or(area.top(), |rect| rect.bottom());
        let bottom_start = below.first().map_or(area.bottom(), |rect| rect.top());
        let (slot, buttons) = if at.y < (top_end + bottom_start) / 2.0 {
            (top, above)
        } else {
            (bottom, below)
        };
        let index = (buttons.iter())
            .filter(|rect| rect.center().y < at.y)
            .count();
        let y = match (
            index.checked_sub(1).and_then(|i| buttons.get(i)),
            buttons.first(),
        ) {
            (Some(before), _) => before.bottom() + 3.0,
            (None, Some(first)) => first.top() - 3.0,
            (None, None) if slot == top => area.top() + 6.0,
            (None, None) => area.bottom() - 8.0,
        };
        Some(Target {
            slot,
            index,
            line: (area.left() + 6.0..=area.right() - 6.0, y),
        })
    }
}

#[cfg(test)]
#[path = "../../test/app/stripe/tests.rs"]
mod tests;
