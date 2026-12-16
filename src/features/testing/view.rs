//! The Tests tool window: the tree of the results on the left, what the selected test said on
//! the right, the whole output for the root.

use super::{
    report::Status,
    results::{self, Filter, Results, Row},
};
use crate::ui;
use eframe::egui::{self, Align2, Color32, FontId, Frame, Margin, RichText, Sense, Ui, pos2, vec2};
use regex::Regex;
use std::{
    path::{Path, PathBuf},
    sync::LazyLock,
};

const ROW_HEIGHT: f32 = 22.0;
const LINE_HEIGHT: f32 = 18.0;

pub enum Action {
    Rerun,
    RerunFailed,
    RunAll,
    Stop,
    /// The tests under a row of the tree.
    Run(Vec<String>),
    /// The source of a case.
    Source(usize),
    /// A place named in the output.
    Open(PathBuf, usize),
}

#[derive(Default)]
pub struct View {
    filter: Filter,
    /// The selected row; empty for the root, which shows the whole output.
    selected: Vec<String>,
    /// The user chose a row: the end of the run does not choose another.
    chosen: bool,
    reveal: bool,
    /// The rows, for this revision of the results and this filter.
    rows: Vec<Row>,
    made: Option<(u64, Filter)>,
}

impl View {
    /// A new run: the tree starts again, what is filtered stays.
    pub fn reset(&mut self) {
        self.selected.clear();
        self.chosen = false;
        self.filter.toggled.clear();
        self.rows.clear();
        self.made = None;
    }

    /// The run is over: its first failure is shown, unless the user is looking at another test.
    pub fn ended(&mut self, results: &Results) {
        if !self.chosen
            && let Some(case) = results.cases.iter().find(|c| c.status == Status::Failed)
        {
            self.selected = case.shown.clone();
            self.reveal = true;
        }
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        results: Option<&Results>,
        again: bool,
        root: &Path,
    ) -> Option<Action> {
        let mut action = None;
        self.toolbar(ui, results, again, &mut action);
        let Some(results) = results else {
            ui.add_space(12.0);
            let t = ui::theme(ui.ctx());
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr!("testing.nothing_ran")).color(t.text_secondary));
            });
            return action;
        };
        if results.running() {
            // The time and the progress.
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(200));
        }
        progress(ui, results);
        let key = (results.revision, self.filter.clone());
        if self.made.as_ref() != Some(&key) {
            self.rows = results::rows(&results.cases, &self.filter);
            self.made = Some(key);
        }
        egui::Panel::left("testing_tree")
            .default_size(360.0)
            .size_range(160.0..=900.0)
            .resizable(true)
            .frame(Frame::NONE)
            .show(ui, |ui| self.tree(ui, results, &mut action));
        egui::CentralPanel::default()
            .frame(Frame::NONE.inner_margin(Margin::symmetric(8, 2)))
            .show(ui, |ui| self.output(ui, results, root, &mut action));
        action
    }

    fn toolbar(
        &mut self,
        ui: &mut Ui,
        results: Option<&Results>,
        again: bool,
        action: &mut Option<Action>,
    ) {
        let t = ui::theme(ui.ctx());
        let running = results.is_some_and(Results::running);
        let failed = results.map_or(0, |r| r.count(Status::Failed));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let keys = crate::i18n::shortcut("Ctrl+F5");
            let rerun = format!("{} ({keys})", tr!("testing.rerun"));
            if ui::icon_button_enabled(ui, "rerun", again && !running, &rerun).clicked() {
                *action = Some(Action::Rerun);
            }
            let stop = format!("{} (Ctrl+F2)", tr!("testing.stop"));
            if ui::icon_button_enabled(ui, "stop", running, &stop).clicked() {
                *action = Some(Action::Stop);
            }
            let all = tr!("testing.run_all");
            if ui::icon_button_enabled(ui, "run", !running, all).clicked() {
                *action = Some(Action::RunAll);
            }
            ui.separator();
            let shown = !self.filter.hide_passed;
            if ui::icon_toggle(ui, "success", shown, tr!("testing.show_passed")).clicked() {
                self.filter.hide_passed = shown;
            }
            let shown = !self.filter.hide_skipped;
            if ui::icon_toggle(ui, "warning", shown, tr!("testing.show_skipped")).clicked() {
                self.filter.hide_skipped = shown;
            }
            for (icon, open, label) in [
                ("expandAll", true, tr!("testing.expand_all")),
                ("collapseAll", false, tr!("testing.collapse_all")),
            ] {
                if ui::icon_button(ui, icon, label).clicked()
                    && let Some(results) = results
                {
                    self.filter.toggled = results::toggled(&results.cases, &self.filter, open);
                }
            }
            if failed > 0 && !running {
                ui.separator();
                let label = trf!("testing.rerun_failed_count", count = failed);
                if ui::button(ui, &label).clicked() {
                    *action = Some(Action::RerunFailed);
                }
            }
            if let Some(results) = results {
                ui.add_space(6.0);
                let (text, color) = summary(results, &t);
                ui.label(RichText::new(text).size(12.5).color(color));
            }
        });
    }

    fn tree(&mut self, ui: &mut Ui, results: &Results, action: &mut Option<Action>) {
        let t = ui::theme(ui.ctx());
        let mut select = None;
        let mut toggle = None;
        let mut area = egui::ScrollArea::vertical()
            .id_salt("testing_tree_rows")
            .auto_shrink([false, false]);
        if std::mem::take(&mut self.reveal)
            && let Some(at) = self.rows.iter().position(|r| r.key == self.selected)
        {
            let offset = (at + 1) as f32 * ROW_HEIGHT - ui.available_height() / 2.0;
            area = area.vertical_scroll_offset(offset.max(0.0));
        }
        area.show_rows(ui, ROW_HEIGHT, self.rows.len() + 1, |ui, range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for index in range {
                // The root: the whole run.
                let Some(row) = index.checked_sub(1).map(|i| &self.rows[i]) else {
                    let (rect, response) = ui::row(ui, self.selected.is_empty());
                    let center = pos2(rect.left() + 16.0, rect.center().y);
                    state_icon(ui, center, overall(results));
                    let font = ui::semibold(12.5);
                    let x = rect.left() + 30.0;
                    let end = ui::paint_text(ui, rect, x, &results.title, t.text, font);
                    let time = duration(results.elapsed().as_secs_f64());
                    let font = FontId::proportional(12.0);
                    ui::paint_text(ui, rect, end + 8.0, &time, t.text_secondary, font);
                    if response.clicked() {
                        select = Some(Vec::new());
                    }
                    continue;
                };
                let (rect, response) = ui::row(ui, self.selected == row.key);
                let x = rect.left() + 16.0 + row.depth as f32 * 16.0;
                if let Some(open) = row.open {
                    ui::paint_chevron(ui, pos2(x + 8.0, rect.center().y), open);
                }
                state_icon(ui, pos2(x + 25.0, rect.center().y), Some(row.status));
                let time = (row.seconds > 0.0).then(|| duration(row.seconds));
                let font = FontId::proportional(12.0);
                let mut right = rect.right() - 10.0;
                if let Some(time) = time {
                    let color = t.text_secondary;
                    let at = pos2(right, rect.center().y);
                    let painted = ui.painter();
                    let drawn = painted.text(at, Align2::RIGHT_CENTER, time, font, color);
                    right = drawn.left() - 8.0;
                }
                let left = x + 38.0;
                let color = match row.status {
                    Status::Skipped => t.text_secondary,
                    _ => t.text,
                };
                let font = FontId::proportional(12.5);
                let width = (right - left).max(10.0);
                let name = ui::elided(ui, &one_line(row.name()), font, color, width);
                let at = pos2(left, rect.center().y - name.size().y / 2.0);
                ui.painter().galley(at, name, color);
                let on_chevron = response
                    .interact_pointer_pos()
                    .is_some_and(|p| p.x < x + 17.0);
                if response.clicked() && row.open.is_some() && on_chevron {
                    toggle = Some(row.key.clone());
                } else if response.clicked() {
                    select = Some(row.key.clone());
                }
                if response.double_clicked() {
                    match row.case {
                        Some(case) => *action = Some(Action::Source(case)),
                        None if !on_chevron => toggle = Some(row.key.clone()),
                        None => {}
                    }
                }
                response.context_menu(|ui| {
                    ui::menu_begin(ui);
                    if ui::menu_item(ui, Some("run"), tr!("testing.run"), None, false).clicked() {
                        *action = Some(Action::Run(row.key.clone()));
                        ui.close();
                    }
                    if let Some(case) = row.case
                        && ui::menu_item(ui, None, tr!("testing.go_to_source"), None, false)
                            .clicked()
                    {
                        *action = Some(Action::Source(case));
                        ui.close();
                    }
                    if ui::menu_item(ui, None, tr!("testing.copy_name"), None, false).clicked() {
                        ui.ctx().copy_text(row.name().to_string());
                        ui.close();
                    }
                });
            }
        });
        if let Some(key) = select {
            self.selected = key;
            self.chosen = true;
        }
        if let Some(key) = toggle
            && !self.filter.toggled.remove(&key)
        {
            self.filter.toggled.insert(key);
        }
    }

    fn output(&self, ui: &mut Ui, results: &Results, root: &Path, action: &mut Option<Action>) {
        // The messages of the tests under the selected row, or everything for the root.
        let mut own: Vec<String> = Vec::new();
        if !self.selected.is_empty() {
            let under = results
                .cases
                .iter()
                .filter(|c| c.shown.starts_with(&self.selected) && !c.message.is_empty());
            let group = !results.cases.iter().any(|c| c.shown == self.selected);
            for case in under {
                if group {
                    if !own.is_empty() {
                        own.push(String::new());
                    }
                    own.push(case.shown[1.min(case.shown.len() - 1)..].join(" › "));
                }
                own.extend(case.message.lines().map(str::to_string));
            }
            if own.is_empty() {
                let case = results.cases.iter().find(|c| c.shown == self.selected);
                own.push(match case.map(|c| c.status) {
                    Some(Status::Skipped) => tr!("testing.was_skipped").into(),
                    Some(Status::Failed) if results.running() => tr!("testing.wait_end").into(),
                    _ => tr!("testing.no_output").into(),
                });
            }
        }
        let error: Vec<String> = results.error.iter().cloned().collect();
        let lines = match (&self.selected.is_empty(), results.lines.is_empty()) {
            (true, true) => &error,
            (true, false) if !error.is_empty() => {
                own = results.lines.iter().chain(&error).cloned().collect();
                &own
            }
            (true, false) => &results.lines,
            _ => &own,
        };
        let t = ui::theme(ui.ctx());
        let font = FontId::monospace(12.5);
        let place = |found: &regex::Captures| locate(&found[1], &results.dir, root);
        egui::ScrollArea::both()
            .id_salt(("testing_output", &self.selected))
            .auto_shrink([false, false])
            .stick_to_bottom(self.selected.is_empty())
            .show_rows(ui, LINE_HEIGHT, lines.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for line in &lines[range] {
                    let color = line_color(line, &t);
                    let link = (line.len() < 2000)
                        .then(|| PLACE.captures(line))
                        .flatten()
                        .and_then(|found| {
                            let range = found.get(0)?.range();
                            let number: usize = found[2].parse().ok()?;
                            Some((range, place(&found)?, number))
                        });
                    let mut job = egui::text::LayoutJob::default();
                    let format = |color: Color32| egui::TextFormat::simple(font.clone(), color);
                    match &link {
                        Some((range, ..)) => {
                            job.append(&line[..range.start], 0.0, format(color));
                            let mut style = format(t.link);
                            style.underline = egui::Stroke::new(1.0, t.link);
                            job.append(&line[range.clone()], 0.0, style);
                            job.append(&line[range.end..], 0.0, format(color));
                        }
                        None => job.append(line, 0.0, format(color)),
                    }
                    job.wrap.max_width = f32::INFINITY;
                    ui.horizontal(|ui| {
                        ui.set_min_height(LINE_HEIGHT);
                        let galley = ui.painter().layout_job(job);
                        let text = galley.clone();
                        let response = ui.add(egui::Label::new(galley).sense(Sense::click()));
                        let Some((range, file, number)) = link else {
                            return;
                        };
                        let over = response.hover_pos().is_some_and(|p| {
                            let at = text.cursor_from_pos(p - response.rect.min).index;
                            let chars = |end: usize| line[..end].chars().count();
                            (chars(range.start)..=chars(range.end)).contains(&at.0)
                        });
                        if over {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            if response.clicked() {
                                *action = Some(Action::Open(file, number.saturating_sub(1)));
                            }
                        }
                    });
                }
            });
    }
}

/// `src/app.rs:12:4`, `C:\app\a.test.ts:3`, `test_a.py:7`, and `(AppTest.java:12)`.
static PLACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"((?:[A-Za-z]:)?[^\s:()<>'\x22│❯]*\.(?:rs|py|java|kt|[cm]?[jt]sx?)):(\d+)(?::\d+)?")
        .expect("places")
});

/// The file an output names, when it is there.
fn locate(name: &str, dir: &Path, root: &Path) -> Option<PathBuf> {
    // Off Windows, `file:///home/a.js` is found as `e:///home/a.js`.
    let name = name.find("://").map_or(name, |at| &name[at + 3..]);
    [dir, root]
        .iter()
        .map(|d| super::modules::normalize(&d.join(name)))
        .find(|p| p.is_file())
}

fn line_color(line: &str, t: &crate::theme::Theme) -> Color32 {
    let start = line.trim_start();
    let failed = ["error", "FAIL", "AssertionError", "E  ", "✖", "× "]
        .iter()
        .any(|m| start.starts_with(m))
        || line.ends_with("... FAILED")
        || line.contains("panicked at");
    match failed {
        true => t.error,
        false => t.text,
    }
}

fn one_line(text: &str) -> String {
    text.replace(['\n', '\r', '\t'], " ")
}

pub fn duration(seconds: f64) -> String {
    if seconds < 1.0 {
        format!("{:.0} ms", (seconds * 1000.0).max(1.0))
    } else if seconds < 60.0 {
        let text = format!("{seconds:.1} s");
        match crate::i18n::shortcut("Shift").as_str() {
            "Shift" => text,
            _ => text.replace('.', ","),
        }
    } else {
        let whole = seconds as u64;
        format!("{} min {:02} s", whole / 60, whole % 60)
    }
}

/// The status of the whole run; none while it goes well and is not over.
fn overall(results: &Results) -> Option<Status> {
    let failed = results.count(Status::Failed) > 0
        || results.error.is_some()
        || (!results.running() && !results.stopped && results.code != Some(0));
    if failed {
        Some(Status::Failed)
    } else if results.running() {
        None
    } else if results.stopped || results.count(Status::Passed) == 0 {
        Some(Status::Skipped)
    } else {
        Some(Status::Passed)
    }
}

fn state_icon(ui: &Ui, center: egui::Pos2, status: Option<Status>) {
    let rect = egui::Rect::from_center_size(center, vec2(14.0, 14.0));
    match status {
        Some(Status::Passed) => ui::paint_icon(ui, "success", rect),
        Some(Status::Failed) => ui::paint_icon(ui, "error", rect),
        Some(Status::Skipped) => ui::paint_icon(ui, "warning", rect),
        None => egui::Spinner::new().paint_at(ui, rect),
    }
}

/// « 12 tests réussis, 1 en échec », or why there are none.
fn summary(results: &Results, t: &crate::theme::Theme) -> (String, Color32) {
    if let Some(error) = &results.error {
        return (one_line(error), t.error);
    }
    let passed = results.count(Status::Passed);
    let failed = results.count(Status::Failed);
    let skipped = results.count(Status::Skipped);
    let plural = |n: usize| if n > 1 { "s" } else { "" };
    let mut parts = Vec::new();
    if failed > 0 {
        parts.push(trf!("testing.count_failed", count = failed));
    }
    if passed > 0 {
        parts.push(trf!(
            "testing.count_passed",
            count = passed,
            plural = plural(passed)
        ));
    }
    if skipped > 0 {
        parts.push(trf!(
            "testing.count_skipped",
            count = skipped,
            plural = plural(skipped)
        ));
    }
    if parts.is_empty() {
        let text = if results.running() {
            tr!("testing.starting")
        } else if results.stopped {
            tr!("testing.stopped")
        } else if results.code == Some(0) {
            tr!("testing.no_tests")
        } else {
            tr!("testing.did_not_run")
        };
        let bad = !results.running() && !results.stopped && results.code != Some(0);
        return (text.into(), if bad { t.error } else { t.text_secondary });
    }
    if results.stopped {
        parts.push(tr!("testing.stopped").to_lowercase());
    }
    let color = if failed > 0 { t.error } else { t.text };
    (parts.join(", "), color)
}

/// A thin bar: how far the run is when the runner says how many tests there are.
fn progress(ui: &mut Ui, results: &Results) {
    let t = ui::theme(ui.ctx());
    let size = vec2(ui.available_width(), 3.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, 1.0, t.separator);
    let done = results.cases.len() as f32;
    let part = match (results.running(), results.total) {
        (false, _) => 1.0,
        (true, 0) => 0.0,
        (true, total) => (done / total as f32).min(1.0),
    };
    let color = match overall(results) {
        Some(Status::Failed) => t.error,
        Some(Status::Skipped) => t.text_disabled,
        _ => t.success,
    };
    let filled = egui::Rect::from_min_size(rect.min, vec2(rect.width() * part, 3.0));
    ui.painter().rect_filled(filled, 1.0, color);
}

#[cfg(test)]
#[path = "../../../test/features/testing/view_tests.rs"]
mod tests;
