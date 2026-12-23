//! The Interactive Rebase dialog, opened from a commit of the log ("Interactively Rebase from
//! Here…"), and the Cherry-Pick Selected Changes dialog, opened from a file of a commit.

use super::*;
use crate::plugins::builtins::git::{
    diff::Hunk,
    rebase::{self as rb, Action, Entry},
};
use crate::ui as kit;
use egui::{
    Align, FontId, Frame, Id, Layout, Margin, Rect, RichText, Sense, Stroke, TextEdit, Ui, pos2,
    vec2,
};

/// Lines of a change shown at most, old and new together.
const SHOWN_LINES: usize = 14;
/// The height of a commit of the list.
const ROW: f32 = 26.0;
/// The dots of the handle a commit is dragged by.
const GRIP: [(f32, f32); 6] = [
    (-3.0, -4.0),
    (3.0, -4.0),
    (-3.0, 0.0),
    (3.0, 0.0),
    (-3.0, 4.0),
    (3.0, 4.0),
];

/// The list of commits of the rebase being prepared.
pub(super) struct Editor {
    /// The commit the others are rebased onto; None from the root of the history.
    base: Option<String>,
    branch: String,
    entries: Vec<Entry>,
    /// Merges were in the range: the rebase leaves them out.
    merges: bool,
    selected: usize,
    /// The row being dragged and the row it would go to.
    dragging: Option<(usize, usize)>,
}

/// Some of the changes of a file of a commit, to bring to the working tree.
pub(super) struct Picker {
    hash: String,
    path: String,
    old: String,
    hunks: Vec<Hunk>,
    chosen: Vec<bool>,
}

/// Moves the item at `from` to `to`, the others shifted.
pub(super) fn move_item<T>(items: &mut Vec<T>, from: usize, to: usize) {
    if from < items.len() && to < items.len() && from != to {
        let item = items.remove(from);
        items.insert(to, item);
    }
}

impl GitPlugin {
    pub(super) fn open_rebase(&mut self, hash: String) {
        if self.snap.state != State::Clean {
            self.toast(tr!("git.rebase_finish_first"), true);
            return;
        }
        let Some(branch) = self.current_branch().map(str::to_string) else {
            self.toast(tr!("git.rebase_detached"), true);
            return;
        };
        let Some(repo) = &self.repo else { return };
        let root = repo
            .read(&["rev-parse", "--verify", "-q", &format!("{hash}^")])
            .is_err();
        match rb::commits(repo, &hash, root) {
            Ok((entries, merges)) if !entries.is_empty() => {
                self.rebase = Some(Editor {
                    base: (!root).then(|| format!("{hash}^")),
                    branch,
                    entries,
                    merges,
                    selected: 0,
                    dragging: None,
                });
            }
            Ok(_) => self.toast(tr!("git.rebase_nothing"), false),
            Err(e) => self.toast(format!("{e:#}"), true),
        }
    }

    /// Continue, Skip and Abort of a rebase stopped on a conflict: Skip leaves out the commit
    /// that stopped it.
    pub(super) fn skip_rebase(&mut self, host: &mut dyn Host) {
        if self.snap.state == State::Rebasing && host.save_files() {
            self.git(tr!("git.skipping"), &["rebase", "--skip"]);
        }
    }

    /// "Rebasing (2/5)" while a rebase stopped.
    pub(super) fn rebase_progress(&self) -> Option<String> {
        let repo = self.repo.as_ref()?;
        if self.snap.state != State::Rebasing {
            return None;
        }
        let (at, of) = rb::progress(repo.git_dir())?;
        Some(trf!("git.rebase_progress", at = at, of = of))
    }

    pub(super) fn rebase_window(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(editor) = &mut self.rebase else {
            return;
        };
        let t = self.theme;
        let (mut start, mut cancel) = (false, false);
        let mut open = true;
        // Alt+Up and Alt+Down move the commit selected, as in IntelliJ.
        let len = editor.entries.len();
        if crate::keymap::pressed(ctx, "git.rebase_up") && editor.selected > 0 {
            move_item(&mut editor.entries, editor.selected, editor.selected - 1);
            editor.selected -= 1;
        }
        if crate::keymap::pressed(ctx, "git.rebase_down") && editor.selected + 1 < len {
            move_item(&mut editor.entries, editor.selected, editor.selected + 1);
            editor.selected += 1;
        }
        egui::Window::new(trf!("git.rebase_title", branch = editor.branch))
            .id(Id::unique("git_rebase"))
            .open(&mut open)
            .default_size([760.0, 520.0])
            .collapsible(false)
            .frame(Frame::window(&ctx.global_style()).inner_margin(Margin::same(10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let selected = editor.selected;
                    for action in Action::ALL {
                        let on = editor.entries.get(selected).map(|e| e.action) == Some(action);
                        if ui.selectable_label(on, action.label()).clicked() {
                            set_action(&mut editor.entries, selected, action);
                        }
                    }
                    ui.separator();
                    let up = kit::icon_button_enabled(
                        ui,
                        "up",
                        selected > 0,
                        &crate::keymap::tip(tr!("git.rebase_move_up"), "git.rebase_up"),
                    );
                    if up.clicked() {
                        move_item(&mut editor.entries, selected, selected - 1);
                        editor.selected -= 1;
                    }
                    let down = kit::icon_button_enabled(
                        ui,
                        "down",
                        selected + 1 < len,
                        &crate::keymap::tip(tr!("git.rebase_move_down"), "git.rebase_down"),
                    );
                    if down.clicked() {
                        move_item(&mut editor.entries, selected, selected + 1);
                        editor.selected += 1;
                    }
                });
                if editor.merges {
                    ui.label(RichText::new(tr!("git.rebase_merges_dropped")).color(t.warning));
                }
                let problem = rb::check(&editor.entries);
                egui::Panel::bottom("git_rebase_actions")
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(0, 6)))
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        if let Some(key) = problem {
                            ui.label(RichText::new(crate::i18n::t(key)).color(t.error));
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            cancel = kit::button(ui, tr!("git.cancel")).clicked();
                            ui.add_enabled_ui(problem.is_none(), |ui| {
                                start = kit::primary_button(ui, tr!("git.rebase_start")).clicked();
                            });
                        });
                    });
                let entry = editor.entries.get(editor.selected).cloned();
                if let Some(entry) =
                    entry.filter(|e| matches!(e.action, Action::Reword | Action::Squash))
                {
                    egui::Panel::bottom("git_rebase_message")
                        .resizable(true)
                        .default_size(150.0)
                        .frame(Frame::NONE.inner_margin(Margin::symmetric(0, 6)))
                        .show(ui, |ui| {
                            let hint = if entry.action == Action::Squash {
                                tr!("git.rebase_squash_message")
                            } else {
                                tr!("git.rebase_new_message")
                            };
                            ui.label(RichText::new(hint).color(t.text_secondary));
                            if let Some(e) = editor.entries.get_mut(editor.selected) {
                                ui.add(
                                    TextEdit::multiline(&mut e.edited)
                                        .desired_rows(5)
                                        .desired_width(f32::INFINITY)
                                        .font(FontId::monospace(13.0)),
                                );
                            }
                        });
                }
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| commits_list(ui, editor, &t));
            });
        if start && let Some(editor) = self.rebase.take() {
            if !host.save_files() {
                self.rebase = Some(editor);
                return;
            }
            let Editor { base, entries, .. } = editor;
            self.spawn(
                tr!("git.rebasing_interactively"),
                After::Nothing,
                move |git| rb::run(git, base.as_deref(), &entries),
            );
        } else if cancel || !open {
            self.rebase = None;
        }
    }

    // ---- Cherry-pick of some changes ------------------------------------------------------

    pub(super) fn open_picker(&mut self, hash: String, change: Change) {
        let Some(repo) = &self.repo else { return };
        let parent = self
            .log
            .rows
            .iter()
            .find(|c| c.hash == hash)
            .and_then(|c| c.parents.first().cloned());
        let base = change.orig.as_deref().unwrap_or(&change.path);
        let old = parent
            .as_deref()
            .and_then(|p| repo.show(p, base))
            .unwrap_or_default();
        let new = repo.show(&hash, &change.path).unwrap_or_default();
        if old.contains('\0') || new.contains('\0') {
            self.toast(tr!("git.pick_binary"), true);
            return;
        }
        let hunks = crate::plugins::builtins::git::diff::hunks(&old, &new);
        if hunks.is_empty() {
            self.toast(tr!("git.pick_nothing"), false);
            return;
        }
        self.picker = Some(Picker {
            hash,
            path: change.path,
            old,
            chosen: vec![true; hunks.len()],
            hunks,
        });
    }

    pub(super) fn picker_window(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        let t = self.theme;
        let (mut apply, mut cancel) = (false, false);
        let mut open = true;
        let title = trf!(
            "git.pick_title",
            path = picker.path,
            hash = picker.hash.get(..8).unwrap_or(&picker.hash)
        );
        egui::Window::new(title)
            .id(Id::unique("git_pick_changes"))
            .open(&mut open)
            .default_size([720.0, 480.0])
            .collapsible(false)
            .frame(Frame::window(&ctx.global_style()).inner_margin(Margin::same(10)))
            .show(ctx, |ui| {
                ui.label(RichText::new(tr!("git.pick_hint")).color(t.text_secondary));
                let chosen = picker.chosen.iter().filter(|c| **c).count();
                egui::Panel::bottom("git_pick_actions")
                    .frame(Frame::NONE.inner_margin(Margin::symmetric(0, 6)))
                    .show_separator_line(false)
                    .show(ui, |ui| {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            cancel = kit::button(ui, tr!("git.cancel")).clicked();
                            ui.add_enabled_ui(chosen > 0, |ui| {
                                apply = kit::primary_button(ui, tr!("git.pick_apply")).clicked();
                            });
                        });
                    });
                egui::CentralPanel::default()
                    .frame(Frame::NONE)
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (hunk, on) in picker.hunks.iter().zip(&mut picker.chosen) {
                                    kit::checkbox(ui, on, &hunk_title(hunk));
                                    hunk_lines(ui, hunk, &t);
                                    ui.add_space(6.0);
                                }
                            });
                    });
            });
        if apply && let Some(picker) = self.picker.take() {
            if !host.save_files() {
                self.picker = Some(picker);
                return;
            }
            let patch = rb::patch(&picker.path, &picker.old, &picker.hunks, &picker.chosen);
            self.spawn(tr!("git.pick_applying"), After::Nothing, move |git| {
                rb::apply(git, &patch)
            });
        } else if cancel || !open {
            self.picker = None;
        }
    }
}

/// Sets the action of a commit; a reword starts from its message.
fn set_action(entries: &mut [Entry], index: usize, action: Action) {
    let Some(entry) = entries.get_mut(index) else {
        return;
    };
    entry.action = action;
    if action == Action::Reword && entry.edited.trim().is_empty() {
        entry.edited = entry.message.clone();
    }
}

/// The commits of the rebase, oldest first as git applies them; a commit is dragged by its
/// handle to its new place.
fn commits_list(ui: &mut Ui, editor: &mut Editor, t: &Theme) {
    ui.label(RichText::new(tr!("git.rebase_order")).color(t.text_secondary));
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut rects: Vec<Rect> = Vec::new();
            let mut chosen = None;
            for index in 0..editor.entries.len() {
                let (rect, response) =
                    ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
                rects.push(rect);
                let selected = editor.selected == index;
                kit::paint_row(ui, rect, selected, response.hovered());
                if response.clicked() {
                    editor.selected = index;
                }
                // The handle.
                let handle = Rect::from_min_size(rect.min, vec2(22.0, ROW));
                let grip = ui.interact(
                    handle,
                    Id::unique(("git_rebase_grip", index)),
                    Sense::drag(),
                );
                for (dx, dy) in GRIP {
                    ui.painter().circle_filled(
                        handle.center() + vec2(dx, dy),
                        1.2,
                        t.text_secondary,
                    );
                }
                if grip.hovered() || grip.dragged() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
                if grip.drag_started() {
                    editor.dragging = Some((index, index));
                    editor.selected = index;
                }
                let entry = &editor.entries[index];
                // The action, as a menu.
                let action_rect = Rect::from_min_size(
                    pos2(rect.left() + 26.0, rect.top() + 2.0),
                    vec2(92.0, ROW - 4.0),
                );
                let mut action = entry.action;
                ui.scope_builder(egui::UiBuilder::new().max_rect(action_rect), |ui| {
                    egui::ComboBox::from_id_salt(("git_rebase_action", index))
                        .selected_text(action.label())
                        .width(86.0)
                        .show_ui(ui, |ui| {
                            for a in Action::ALL {
                                ui.selectable_value(&mut action, a, a.label());
                            }
                        });
                });
                if action != entry.action {
                    chosen = Some((index, action));
                }
                let x = rect.left() + 128.0;
                let hash = entry.hash.get(..8).unwrap_or(&entry.hash);
                let end =
                    kit::paint_text(ui, rect, x, hash, t.text_secondary, FontId::monospace(12.5));
                let subject = match entry.action {
                    Action::Reword if !entry.edited.trim().is_empty() => {
                        entry.edited.lines().next().unwrap_or("").to_string()
                    }
                    _ => entry.subject.clone(),
                };
                let color = match entry.action {
                    Action::Drop => t.text_disabled,
                    Action::Squash | Action::Fixup => t.text_secondary,
                    _ => t.text,
                };
                let text_end = kit::paint_text(
                    ui,
                    rect,
                    end + 10.0,
                    &subject,
                    color,
                    FontId::proportional(13.0),
                );
                if entry.action == Action::Drop {
                    let y = rect.center().y;
                    ui.painter().line_segment(
                        [pos2(end + 10.0, y), pos2(text_end, y)],
                        Stroke::new(1.0, t.text_disabled),
                    );
                }
            }
            if let Some((index, action)) = chosen {
                editor.selected = index;
                set_action(&mut editor.entries, index, action);
            }
            // Dragging: a line where the commit would go.
            if let Some((from, _)) = editor.dragging {
                let pointer = ui.ctx().pointer_interact_pos();
                let to = pointer
                    .map(|p| {
                        rects
                            .iter()
                            .position(|r| p.y < r.center().y + ROW / 2.0)
                            .unwrap_or(rects.len().saturating_sub(1))
                    })
                    .unwrap_or(from);
                editor.dragging = Some((from, to));
                if let Some(r) = rects.get(to) {
                    let y = if to > from { r.bottom() } else { r.top() };
                    ui.painter().line_segment(
                        [pos2(r.left(), y), pos2(r.right(), y)],
                        Stroke::new(2.0, t.accent),
                    );
                }
                if !ui.input(|i| i.pointer.any_down()) {
                    move_item(&mut editor.entries, from, to);
                    editor.selected = to;
                    editor.dragging = None;
                }
            }
        });
}

/// What a change does, in words: the lines of the commit it is on.
fn hunk_title(hunk: &Hunk) -> String {
    let at = |range: &std::ops::Range<usize>| {
        if range.len() <= 1 {
            format!("{}", range.start + 1)
        } else {
            format!("{}–{}", range.start + 1, range.end)
        }
    };
    if hunk.new.is_empty() {
        trf!("git.pick_removed", lines = at(&hunk.old))
    } else if hunk.old.is_empty() {
        trf!("git.pick_added", lines = at(&hunk.new))
    } else {
        trf!("git.pick_changed", lines = at(&hunk.new))
    }
}

/// The old lines of a change in red and its new ones in green.
fn hunk_lines(ui: &mut Ui, hunk: &Hunk, t: &Theme) {
    let font = FontId::monospace(12.0);
    let lines = hunk
        .before
        .lines()
        .map(|l| ('-', l, t.deleted))
        .chain(hunk.after.lines().map(|l| ('+', l, t.added)));
    let total = hunk.before.lines().count() + hunk.after.lines().count();
    Frame::NONE
        .inner_margin(Margin {
            left: 26,
            right: 0,
            top: 0,
            bottom: 0,
        })
        .show(ui, |ui| {
            for (sign, line, color) in lines.take(SHOWN_LINES) {
                ui.label(
                    RichText::new(format!("{sign} {line}"))
                        .font(font.clone())
                        .color(color),
                );
            }
            if total > SHOWN_LINES {
                ui.label(
                    RichText::new(trf!("git.pick_more", count = total - SHOWN_LINES))
                        .color(t.text_secondary),
                );
            }
        });
}

#[cfg(test)]
#[path = "../../../../../test/plugins/builtins/git/plugin/rebase/tests.rs"]
mod tests;
