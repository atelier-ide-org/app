//! The Pull Requests window: the list, a pull request with its files and its conversation, and
//! the dialogs of its actions.

use super::*;
use crate::ui;
use egui::{Align, FontId, Layout, RichText, Sense, TextEdit, Ui};
use egui_commonmark::CommonMarkViewer;
use forge::Checks;
use pull::FileChange;

/// The words and the color of the state of a review, or of the decision on a pull request.
fn review_state(state: &str, t: &ui::Theme) -> (&'static str, egui::Color32) {
    match state {
        "APPROVED" => (tr!("github.approved"), t.added),
        "CHANGES_REQUESTED" => (tr!("github.changes_requested"), t.deleted),
        "REVIEW_REQUIRED" => (tr!("github.review_required"), t.modified),
        "COMMENTED" => (tr!("github.commented"), t.text_secondary),
        "DISMISSED" => (tr!("github.dismissed"), t.text_disabled),
        "PENDING" => (tr!("github.pending"), t.text_secondary),
        _ => ("", t.text_secondary),
    }
}

/// The words and the color of the checks of a pull request.
fn checks_state(checks: Checks, t: &ui::Theme) -> Option<(&'static str, egui::Color32)> {
    match checks {
        Checks::None => None,
        Checks::Pending => Some((tr!("github.checks_pending"), t.modified)),
        Checks::Passing => Some((tr!("github.checks_passing"), t.added)),
        Checks::Failing => Some((tr!("github.checks_failing"), t.deleted)),
    }
}

/// The words of the state of a pull request.
fn pull_state(state: &str, draft: bool) -> &'static str {
    match (state, draft) {
        ("MERGED", _) => tr!("github.merged"),
        ("CLOSED", _) => tr!("github.closed"),
        (_, true) => tr!("github.draft"),
        _ => tr!("github.open"),
    }
}

fn state_label(state: StateFilter) -> &'static str {
    match state {
        StateFilter::Open => tr!("github.open"),
        StateFilter::Closed => tr!("github.closed"),
        StateFilter::Merged => tr!("github.merged"),
        StateFilter::All => tr!("github.state_all"),
    }
}

fn secondary(ui: &mut Ui, text: impl Into<String>) {
    let t = ui::theme(ui.ctx());
    ui.add(egui::Label::new(RichText::new(text.into()).color(t.text_secondary)).wrap());
}

/// A text box of several lines, as wide as the window.
fn text_box(ui: &mut Ui, text: &mut String, hint: &str, rows: usize) {
    ui.add(
        TextEdit::multiline(text)
            .hint_text(hint)
            .desired_rows(rows)
            .desired_width(f32::INFINITY),
    );
}

impl GitHubPlugin {
    // ---- The list -------------------------------------------------------------------------

    pub(super) fn list_view(&mut self, ui: &mut Ui) {
        let t = ui::theme(ui.ctx());
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            for (filter, label) in [
                (Filter::All, tr!("github.filter_all")),
                (Filter::Mine, tr!("github.filter_mine")),
                (Filter::ReviewRequested, tr!("github.filter_review")),
            ] {
                if ui.selectable_label(self.filter == filter, label).clicked()
                    && self.filter != filter
                {
                    self.filter = filter;
                    changed = true;
                }
            }
            ui.separator();
            egui::ComboBox::from_id_salt("github_state")
                .selected_text(state_label(self.state))
                .width(90.0)
                .show_ui(ui, |ui| {
                    for state in [
                        StateFilter::Open,
                        StateFilter::Merged,
                        StateFilter::Closed,
                        StateFilter::All,
                    ] {
                        changed |= ui
                            .selectable_value(&mut self.state, state, state_label(state))
                            .changed();
                    }
                });
        });
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 96.0).max(80.0);
            ui::search_field(ui, &mut self.search, tr!("github.search"), width);
            if ui::icon_button(ui, "refresh", tr!("github.refresh")).clicked() {
                changed = true;
            }
            if ui::icon_button(ui, "branch", tr!("github.branch_pull_request")).clicked() {
                self.show(None);
            }
            if ui::icon_button(ui, "add", tr!("github.command_create")).clicked() {
                self.open_create();
            }
            if self.listing.is_some() {
                ui.spinner();
            }
        });
        if changed {
            // The answer for the filters before is dropped.
            self.listing = None;
            self.refresh_list();
        }
        ui.add_space(4.0);
        let mut open = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| match &self.list {
                None => {}
                Some(Err(error)) => secondary(ui, error.as_str()),
                Some(Ok(list)) => {
                    let query = self.search.trim().to_lowercase();
                    let mut shown = 0;
                    for pull in list.iter().filter(|p| {
                        query.is_empty()
                            || p.title.to_lowercase().contains(&query)
                            || p.author.to_lowercase().contains(&query)
                            || p.head.to_lowercase().contains(&query)
                            || format!("#{}", p.number).contains(&query)
                    }) {
                        shown += 1;
                        if summary_row(ui, pull, &t).clicked() {
                            open = Some(pull.number);
                        }
                    }
                    if shown == 0 {
                        secondary(ui, tr!("github.no_pull_requests"));
                    }
                }
            });
        if let Some(number) = open {
            self.show(Some(number));
        }
    }

    // ---- A pull request -------------------------------------------------------------------

    pub(super) fn detail_view(&mut self, ui: &mut Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        let url = match &self.pull {
            Some(Ok(Some(pull))) => Some(pull.url.clone()),
            _ => None,
        };
        let mut back = false;
        ui.horizontal(|ui| {
            back = ui::icon_button(ui, "arrowLeft", tr!("github.back")).clicked();
            if ui::icon_button(ui, "refresh", tr!("github.refresh")).clicked() {
                self.fetching = None;
                self.refresh();
            }
            if let Some(url) = &url
                && ui::icon_button(ui, "openNewTab", tr!("github.open_browser")).clicked()
            {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            if self.fetching.is_some() {
                ui.spinner();
            }
            if let Some(action) = &self.action {
                ui.spinner();
                secondary(ui, format!("{}…", action.label));
            }
        });
        if back {
            self.detail = false;
            if self.list.is_none() {
                self.refresh_list();
            }
            return;
        }
        ui.add_space(4.0);
        let pull = match &self.pull {
            Some(Ok(Some(pull))) => pull.clone(),
            None => return,
            Some(Ok(None)) => {
                secondary(ui, tr!("github.no_pull_request"));
                if ui::button(ui, tr!("github.command_create")).clicked() {
                    self.open_create();
                }
                return;
            }
            Some(Err(error)) => {
                secondary(ui, error.clone());
                return;
            }
        };
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| self.pull_view(ui, &pull, &t, host));
    }

    fn pull_view(&mut self, ui: &mut Ui, pull: &Pull, t: &ui::Theme, host: &mut dyn Host) {
        ui.add(
            egui::Label::new(
                RichText::new(format!("#{} {}", pull.number, pull.title)).font(ui::semibold(14.0)),
            )
            .wrap(),
        );
        secondary(
            ui,
            format!(
                "{} · {} → {} · {}",
                pull_state(&pull.state, pull.draft),
                pull.head,
                pull.base,
                pull.author
            ),
        );
        ui.horizontal_wrapped(|ui| {
            let (decision, color) = review_state(&pull.decision, t);
            if !decision.is_empty() {
                ui.label(RichText::new(decision).color(color));
            }
            if let Some((checks, color)) = checks_state(pull.checks, t) {
                ui.label(RichText::new(checks).color(color));
            }
        });
        ui.add_space(4.0);
        let busy = self.action.is_some();
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if ui::button(ui, tr!("github.checkout")).clicked() {
                    let call = forge::checkout(self.forge(), pull.number);
                    self.run(tr!("github.checking_out").into(), vec![call], Then::Files);
                }
                if pull.state == "OPEN" {
                    if ui::button(ui, tr!("github.merge_dialog")).clicked() {
                        self.dialog = Some(Dialog::Merge {
                            number: pull.number,
                            base: pull.base.clone(),
                            method: MergeMethod::Merge,
                            delete_branch: false,
                        });
                    }
                    if ui::button(ui, tr!("github.close")).clicked() {
                        self.dialog = Some(Dialog::Close {
                            number: pull.number,
                        });
                    }
                }
            });
        });
        ui.add_space(8.0);
        ui::section(ui, tr!("github.description"));
        if pull.body.trim().is_empty() {
            secondary(ui, tr!("github.no_description"));
        } else {
            CommonMarkViewer::new().show(ui, &mut self.markdown, &pull.body);
        }
        ui.add_space(8.0);
        self.files_view(ui, pull, t);
        ui.add_space(8.0);
        reviews_view(ui, pull, t);
        ui.add_space(8.0);
        self.threads_view(ui, pull, t, host);
        ui.add_space(8.0);
        ui::section(ui, &trf!("github.comments", count = pull.comments.len()));
        for comment in &pull.comments {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(&comment.author).strong());
                ui.label(
                    RichText::new(day(&comment.date))
                        .small()
                        .color(t.text_secondary),
                );
            });
            ui.add(egui::Label::new(comment.body.trim()).wrap());
            ui.add_space(4.0);
        }
        text_box(ui, &mut self.draft.comment, tr!("github.comment_hint"), 3);
        let comment = self.draft.comment.trim().to_string();
        ui.add_enabled_ui(!busy && !comment.is_empty(), |ui| {
            if ui::button(ui, tr!("github.add_comment")).clicked() {
                let call = forge::comment(self.forge(), pull.number, &comment);
                self.run(tr!("github.commenting").into(), vec![call], Then::Reload);
            }
        });
        ui.add_space(10.0);
        self.review_box(ui, pull, busy);
    }

    fn files_view(&mut self, ui: &mut Ui, pull: &Pull, t: &ui::Theme) {
        ui::section(ui, &trf!("github.files", count = pull.files.len()));
        for file in &pull.files {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&file.path).font(FontId::monospace(12.5)));
                ui.label(RichText::new(format!("+{}", file.additions)).color(t.added));
                ui.label(RichText::new(format!("−{}", file.deletions)).color(t.deleted));
                if ui::icon_button(ui, "diff", tr!("github.show_diff")).clicked() {
                    self.open_diff(pull, file.path.clone(), file.old_path.clone());
                }
                let open = self.lines.as_ref().is_some_and(|(p, _)| *p == file.path);
                if ui::icon_toggle(ui, "edit", open, tr!("github.comment_lines")).clicked() {
                    self.open_lines(pull, file.path.clone(), file.old_path.clone());
                }
                if self
                    .lines_job
                    .as_ref()
                    .is_some_and(|(p, _)| *p == file.path)
                {
                    ui.spinner();
                }
            });
            self.lines_view(ui, file, t);
        }
        if !self.draft.lines.is_empty() {
            ui.add_space(4.0);
            ui::section(
                ui,
                &trf!("github.pending_comments", count = self.draft.lines.len()),
            );
            let mut removed = None;
            for (i, c) in self.draft.lines.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    if ui::icon_button(ui, "close", tr!("github.remove")).clicked() {
                        removed = Some(i);
                    }
                    ui.label(RichText::new(format!("{}:{}", c.path, c.line)).color(t.link));
                    ui.label(c.body.trim());
                });
            }
            if let Some(i) = removed {
                self.draft.lines.remove(i);
            }
        }
    }

    /// The lines of a file of the pull request, a click on one writes a comment on it.
    fn lines_view(&mut self, ui: &mut Ui, file: &FileChange, t: &ui::Theme) {
        let Some((path, rows)) = &self.lines else {
            return;
        };
        if *path != file.path {
            return;
        }
        let font = FontId::monospace(12.0);
        let mut clicked = None;
        let mut add = false;
        let mut cancel = false;
        egui::Frame::new()
            .stroke(egui::Stroke::new(1.0, t.border))
            .inner_margin(4)
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for row in rows {
                    use super::super::diff::RowKind;
                    if row.kind == RowKind::Fold {
                        ui.label(
                            RichText::new(trf!("github.hidden_lines", count = row.hidden))
                                .font(font.clone())
                                .color(t.text_secondary),
                        );
                        continue;
                    }
                    let (sign, color) = match row.kind {
                        RowKind::Deleted => ('-', t.deleted),
                        RowKind::Inserted => ('+', t.added),
                        _ => (' ', t.text),
                    };
                    let number = |n: &Option<(usize, String)>| {
                        n.as_ref().map(|(n, _)| n.to_string()).unwrap_or_default()
                    };
                    let line = row
                        .new
                        .as_ref()
                        .or(row.old.as_ref())
                        .map(|(_, l)| l.as_str())
                        .unwrap_or("");
                    let text = format!(
                        "{:>5} {:>5} {sign} {line}",
                        number(&row.old),
                        number(&row.new)
                    );
                    let response = ui.add(
                        egui::Label::new(RichText::new(text).font(font.clone()).color(color))
                            .sense(Sense::click()),
                    );
                    let target = match (&row.new, &row.old) {
                        (Some((n, _)), _) => Some((*n, false)),
                        (None, Some((n, _))) => Some((*n, true)),
                        _ => None,
                    };
                    if response.on_hover_text(tr!("github.comment_line")).clicked() {
                        clicked = target;
                    }
                    if let (Some((at, old)), Some((p, l, o, text))) =
                        (target, self.draft.on_line.as_mut())
                        && *p == file.path
                        && *l == at
                        && *o == old
                    {
                        ui.add_space(2.0);
                        text_box(ui, text, tr!("github.comment_hint"), 2);
                        ui.horizontal(|ui| {
                            add = ui::primary_button(ui, tr!("github.add_line_comment")).clicked();
                            cancel = ui::button(ui, tr!("git.cancel")).clicked();
                        });
                        ui.add_space(2.0);
                    }
                }
            });
        if let Some((line, old)) = clicked {
            self.draft.on_line = Some((file.path.clone(), line, old, String::new()));
        }
        if add
            && let Some((path, line, old_side, body)) = self.draft.on_line.take()
            && !body.trim().is_empty()
        {
            self.draft.lines.push(LineComment {
                path,
                line,
                old_side,
                body,
            });
        }
        if cancel {
            self.draft.on_line = None;
        }
    }

    fn threads_view(&mut self, ui: &mut Ui, pull: &Pull, t: &ui::Theme, host: &mut dyn Host) {
        ui::section(
            ui,
            &trf!("github.conversations", count = pull.threads.len()),
        );
        if pull.threads.is_empty() {
            secondary(ui, tr!("github.no_comments"));
        }
        let mut open = None;
        for thread in &pull.threads {
            let place = match thread.line {
                Some(line) => format!("{}:{line}", thread.path),
                None => format!("{} · {}", thread.path, tr!("github.outdated")),
            };
            let link = ui
                .link(RichText::new(place).color(t.link))
                .on_hover_text(tr!("github.open_file"));
            if link.clicked() {
                open = Some((thread.path.clone(), thread.line));
            }
            for (i, comment) in thread.comments.iter().enumerate() {
                ui.horizontal_wrapped(|ui| {
                    if i > 0 {
                        ui.add_space(14.0);
                    }
                    ui.label(RichText::new(&comment.author).strong());
                    ui.label(
                        RichText::new(day(&comment.date))
                            .small()
                            .color(t.text_secondary),
                    );
                });
                ui.horizontal(|ui| {
                    if i > 0 {
                        ui.add_space(14.0);
                    }
                    ui.add(egui::Label::new(comment.body.trim()).wrap());
                });
            }
            ui.add_space(6.0);
        }
        if let Some((path, line)) = open {
            let path = self.root.join(path);
            match line {
                Some(line) => host.open_at(path, line.saturating_sub(1), 0, 0),
                None => host.open_file(path),
            }
        }
    }

    fn review_box(&mut self, ui: &mut Ui, pull: &Pull, busy: bool) {
        ui::section(ui, tr!("github.review"));
        text_box(ui, &mut self.draft.review, tr!("github.review_hint"), 3);
        if !self.draft.lines.is_empty() {
            secondary(
                ui,
                trf!("github.review_with_lines", count = self.draft.lines.len()),
            );
        }
        let empty = self.draft.review.trim().is_empty() && self.draft.lines.is_empty();
        let mut verdict = None;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                if ui::primary_button(ui, tr!("github.approve")).clicked() {
                    verdict = Some(Verdict::Approve);
                }
                // GitHub wants the reason of the changes asked.
                let reason = !self.draft.review.trim().is_empty();
                ui.add_enabled_ui(reason, |ui| {
                    if ui::button(ui, tr!("github.request_changes")).clicked() {
                        verdict = Some(Verdict::RequestChanges);
                    }
                });
                ui.add_enabled_ui(!empty, |ui| {
                    if ui::button(ui, tr!("github.comment_review")).clicked() {
                        verdict = Some(Verdict::Comment);
                    }
                });
            });
        });
        if let Some(verdict) = verdict {
            self.submit_review(pull, verdict);
        }
    }

    // ---- Dialogs --------------------------------------------------------------------------

    pub(super) fn dialog_window(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let (mut ok, mut cancel) = (false, false);
        let modal = ui::modal(ctx, "github_dialog").show(ctx, |ui| {
            ui.set_width(480.0);
            ui.spacing_mut().item_spacing.y = 8.0;
            match &mut dialog {
                Dialog::Merge {
                    number,
                    base,
                    method,
                    delete_branch,
                } => {
                    ui::dialog_title(ui, &trf!("github.merge_title", number = number));
                    ui.label(trf!("github.merge_text", base = base));
                    for (m, label) in [
                        (MergeMethod::Merge, tr!("github.merge_commit")),
                        (MergeMethod::Squash, tr!("github.merge_squash")),
                        (MergeMethod::Rebase, tr!("github.merge_rebase")),
                    ] {
                        if ui::radio(ui, *method == m, label).clicked() {
                            *method = m;
                        }
                    }
                    ui::checkbox(ui, delete_branch, tr!("github.delete_branch"));
                    (ok, cancel) = ui::dialog_buttons(ui, tr!("github.merge"));
                }
                Dialog::Close { number } => {
                    ui::dialog_title(ui, &trf!("github.close_title", number = number));
                    ui.label(tr!("github.close_text"));
                    (ok, cancel) = ui::dialog_buttons(ui, tr!("github.close"));
                }
                Dialog::Create {
                    branch,
                    base,
                    title,
                    body,
                    draft,
                } => {
                    ui::dialog_title(ui, tr!("github.command_create"));
                    secondary(ui, trf!("github.create_from", branch = branch));
                    ui.horizontal(|ui| {
                        ui.label(tr!("github.base"));
                        ui.add(TextEdit::singleline(base).desired_width(200.0));
                    });
                    ui.add(
                        TextEdit::singleline(title)
                            .hint_text(tr!("github.title"))
                            .desired_width(f32::INFINITY),
                    );
                    text_box(ui, body, tr!("github.body_hint"), 8);
                    ui::checkbox(ui, draft, tr!("github.create_draft"));
                    ui.add_space(10.0);
                    cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cancel |= ui::button(ui, tr!("git.cancel")).clicked();
                        let ready = !title.trim().is_empty() && !base.trim().is_empty();
                        ui.add_enabled_ui(ready, |ui| {
                            ok = ui::primary_button(ui, tr!("github.create")).clicked();
                        });
                    });
                }
            }
        });
        cancel |= modal.should_close();
        if !ok {
            if !cancel {
                self.dialog = Some(dialog);
            }
            return;
        }
        let forge = self.forge();
        match dialog {
            Dialog::Merge {
                number,
                method,
                delete_branch,
                ..
            } => {
                let call = forge::merge(forge, number, method, delete_branch);
                self.run(tr!("github.merging").into(), vec![call], Then::ReloadAll);
            }
            Dialog::Close { number } => {
                let call = forge::close(forge, number);
                self.run(tr!("github.closing").into(), vec![call], Then::ReloadAll);
            }
            Dialog::Create {
                branch,
                base,
                title,
                body,
                draft,
            } => {
                if self.action.is_some() {
                    return;
                }
                let root = self.root.clone();
                let call = forge::create(forge, &branch, base.trim(), title.trim(), &body, draft);
                let job = thread::spawn(move || {
                    forge::push(&root, forge, &branch)?;
                    forge::run(&root, forge, &call)
                });
                self.action = Some(Action {
                    label: tr!("github.creating").into(),
                    job,
                    then: Then::ShowBranch,
                });
            }
        }
    }
}

/// A pull request of the list: its title, then who opened it, its branches, its checks and its
/// review.
fn summary_row(ui: &mut Ui, pull: &Summary, t: &ui::Theme) -> egui::Response {
    let response = egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(4, 4))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(
                egui::Label::new(
                    RichText::new(format!("#{} {}", pull.number, pull.title)).color(t.text),
                )
                .truncate(),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let small = |text: String, color| RichText::new(text).small().color(color);
                ui.label(small(
                    format!("{} · {} → {}", pull.author, pull.head, pull.base),
                    t.text_secondary,
                ));
                if pull.state != "OPEN" || pull.draft {
                    ui.label(small(
                        pull_state(&pull.state, pull.draft).into(),
                        t.text_secondary,
                    ));
                }
                if let Some((checks, color)) = checks_state(pull.checks, t) {
                    ui.label(small(checks.into(), color));
                }
                let (review, color) = review_state(&pull.review, t);
                if !review.is_empty() {
                    ui.label(small(review.into(), color));
                }
            });
        })
        .response
        .interact(Sense::click());
    if response.hovered() {
        ui.painter()
            .rect_filled(response.rect, 2.0, t.text.gamma_multiply(0.04));
    }
    ui.separator();
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The reviews written on the pull request.
fn reviews_view(ui: &mut Ui, pull: &Pull, t: &ui::Theme) {
    let written: Vec<_> = pull
        .reviews
        .iter()
        .filter(|r| !r.body.trim().is_empty() || r.state != "COMMENTED")
        .collect();
    ui::section(ui, &trf!("github.reviews", count = written.len()));
    if written.is_empty() {
        secondary(ui, tr!("github.no_reviews"));
    }
    for review in written {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(&review.author).strong());
            let (state, color) = review_state(&review.state, t);
            ui.label(RichText::new(state).color(color));
            ui.label(
                RichText::new(day(&review.date))
                    .small()
                    .color(t.text_secondary),
            );
        });
        if !review.body.trim().is_empty() {
            ui.add(egui::Label::new(review.body.trim()).wrap());
        }
        ui.add_space(4.0);
    }
}
