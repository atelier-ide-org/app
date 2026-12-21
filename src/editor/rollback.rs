//! Rollback Lines, as IntelliJ's: a change marked in the gutter goes back to what it was at
//! HEAD, as an edit that can be undone. A click on the marker opens a popup with the old lines
//! and the button; Ctrl+Alt+Z and the context menus put back the change at the caret or the
//! line clicked.

use super::EditorState;
use crate::plugins::builtin::{LineMark, MarkKind, Revert};
use eframe::egui::{self, FontId, Id, Pos2, Rect};
use std::sync::Arc;

/// What the editor knows of Rollback Lines between two frames.
#[derive(Default)]
pub(super) struct RollbackState {
    /// The popup of a change marker: the change, and where it opens.
    popup: Option<Popup>,
    /// The context menu of the text asked to put back the change at the caret.
    pub(super) menu: bool,
    /// The line the gutter menu was opened on.
    pub(super) gutter_line: Option<usize>,
    /// A change chosen in a menu, put back with the next frame.
    pub(super) chosen: Option<Arc<Revert>>,
}

struct Popup {
    kind: MarkKind,
    before: Arc<str>,
    revert: Arc<Revert>,
    at: Pos2,
    /// The revision of the text it opened on: an edit closes it, its change has moved.
    rev: u64,
    /// The pass it opened in: the press that opened it does not close it.
    pass: u64,
}

/// The change to put back for `line`: the one over the line, or lines deleted right above or
/// below it.
pub(super) fn revert_at(marks: &[LineMark], line: usize) -> Option<Arc<Revert>> {
    let over = marks
        .iter()
        .find(|m| m.kind != MarkKind::Deleted && m.line == line);
    let deleted = || {
        marks
            .iter()
            .filter(|m| m.kind == MarkKind::Deleted)
            .find(|m| m.line == line || m.line == line + 1)
    };
    over.or_else(deleted).and_then(|m| m.revert.clone())
}

/// The marker under the pointer, `fraction` being how far down the row of `line` it is: a
/// deletion is drawn on the border between two lines.
pub(super) fn mark_at(marks: &[LineMark], line: usize, fraction: f32) -> Option<&LineMark> {
    let deleted = |at: usize| {
        marks
            .iter()
            .find(|m| m.kind == MarkKind::Deleted && m.line == at)
    };
    let border = if fraction < 0.35 {
        deleted(line)
    } else if fraction > 0.65 {
        deleted(line + 1)
    } else {
        None
    };
    border
        .or_else(|| {
            marks
                .iter()
                .find(|m| m.kind != MarkKind::Deleted && m.line == line)
        })
        .filter(|m| m.revert.is_some())
}

impl EditorState {
    /// Puts a change back as it was, in one edit that can be undone; the caret goes to it.
    pub(super) fn rollback_lines(&mut self, text: &mut String, revert: &Revert) {
        let (range, old) = revert.edit(text);
        let start = range.start;
        self.replace_range(text, range, &old);
        self.clear_extras();
        self.select(start, start);
        self.rollback.popup = None;
    }

    /// Opens the popup of the marker `mark`, at `at`.
    pub(super) fn open_change_popup(&mut self, ui: &egui::Ui, mark: &LineMark, at: Pos2) {
        let Some(revert) = mark.revert.clone() else {
            return;
        };
        self.rollback.popup = Some(Popup {
            kind: mark.kind,
            before: mark.before.clone().unwrap_or_else(|| "".into()),
            revert,
            at,
            rev: self.rev,
            pass: ui.ctx().cumulative_pass_nr(),
        });
    }

    pub(super) fn change_popup_open(&self) -> bool {
        self.rollback.popup.is_some()
    }

    /// Draws the popup of a change marker. True when its change was put back.
    pub(super) fn change_popup(
        &mut self,
        ui: &egui::Ui,
        id: Id,
        text: &mut String,
        font: FontId,
        editable: bool,
    ) -> bool {
        let Some(popup) = &self.rollback.popup else {
            return false;
        };
        if popup.rev != self.rev || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.rollback.popup = None;
            return false;
        }
        let t = crate::ui::theme(ui.ctx());
        let (kind, revert, at, pass) = (popup.kind, popup.revert.clone(), popup.at, popup.pass);
        let shown = shown_lines(&popup.before);
        let mut rollback = false;
        let area = egui::Area::new(id.with("git_change_popup"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_max_width(640.0);
                    crate::ui::menu_begin(ui);
                    if editable
                        && crate::ui::menu_item(
                            ui,
                            None,
                            tr!("editor_menu.rollback_lines"),
                            Some("Ctrl+Alt+Z"),
                            false,
                        )
                        .clicked()
                    {
                        rollback = true;
                    }
                    if kind != MarkKind::Added {
                        let title = match kind {
                            MarkKind::Deleted => tr!("git_change_deleted"),
                            _ => tr!("git_change_before"),
                        };
                        ui.label(egui::RichText::new(title).small().color(t.text_secondary));
                        egui::Frame::new()
                            .fill(kind.color().gamma_multiply(0.12))
                            .inner_margin(egui::Margin::symmetric(6, 4))
                            .corner_radius(t.components.popup.radius)
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(shown).font(font).color(t.text));
                            });
                    }
                });
            });
        if rollback {
            self.rollback_lines(text, &revert);
            return true;
        }
        // A press elsewhere closes it, not the one that opened it.
        let outside = ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|p| !area.response.rect.contains(p))
        });
        if outside && ui.ctx().cumulative_pass_nr() != pass {
            self.rollback.popup = None;
        }
        false
    }

    /// Where the popup of a change marker is, for the clicks of the editor to leave it alone.
    pub(super) fn change_popup_rect(&self, ctx: &egui::Context, id: Id) -> Option<Rect> {
        self.rollback.popup.as_ref()?;
        ctx.memory(|m| m.area_rect(id.with("git_change_popup")))
    }
}

/// The old lines, a long block cut: the popup stays on the screen.
fn shown_lines(before: &str) -> String {
    const MAX_LINES: usize = 30;
    let mut text: String = before
        .lines()
        .take(MAX_LINES)
        .collect::<Vec<_>>()
        .join("\n");
    let more = before.lines().count().saturating_sub(MAX_LINES);
    if more > 0 {
        text.push_str(&format!("\n… (+{more})"));
    }
    if text.is_empty() { " ".into() } else { text }
}

#[cfg(test)]
#[path = "../../test/editor/rollback/tests.rs"]
mod tests;
