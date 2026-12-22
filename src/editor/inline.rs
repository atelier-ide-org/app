//! The inline completion of the AI assistant in the editor: its keys, and the suggestion drawn
//! dimmed after the caret ([`crate::features::ai::inline`] asks for it and keeps it).
//!
//! The first line of a suggestion is drawn at the caret, the rest of the real line moved after
//! it (only drawn there: the text is not changed). Its other lines are drawn below, in a box over
//! the lines that follow: the editor lays out one row per line of the text, and a suggestion
//! shown for a moment is not worth rows of its own. The rest of the real line then follows the
//! last line of the suggestion, where it will be once accepted.

use super::{EditorState, Options, column_of, display};
use crate::features::ai::inline::View;
use eframe::egui::{self, Key, Modifiers, Pos2, Rect, Ui, pos2, text::CCursor, vec2};

impl EditorState {
    /// Inline completion is offered in this editor, for the file at `path` (none for a document
    /// never saved). Editors that do not call it (diffs, previews) never ask for suggestions.
    pub fn allow_inline_completion(&mut self, path: Option<&std::path::Path>) {
        self.inline.allow(path);
    }

    /// Another list of the editor is open over the text: no suggestion then.
    fn inline_blocked_by_popup(&self) -> bool {
        self.assist.popup.is_some() || self.assist.chooser.is_some()
    }

    /// The keys of a suggestion shown: Accept, Accept Word, Dismiss, as the keymap binds them.
    /// None when no suggestion is shown, or for another key: it then does what it always does.
    pub(super) fn inline_key(&mut self, text: &mut String, key: Key, m: Modifiers) -> Option<bool> {
        self.inline.shown_for(self.cursor, self.rev)?;
        if self.inline_blocked_by_popup() || self.has_extras() || !self.selection().is_empty() {
            return None;
        }
        let bound = |id: &str| crate::keymap::bound(id, key, m);
        if bound("ai.inline.dismiss") {
            self.inline.dismiss();
            return Some(false);
        }
        let word = bound("ai.inline.accept_word");
        if !word && !bound("ai.inline.accept") {
            return None;
        }
        let insert = self.inline.take(word)?;
        // One change: one step of Undo.
        self.replace(text, self.cursor..self.cursor, &insert, false);
        if word {
            self.inline.accepted(self.cursor, self.rev);
        }
        Some(true)
    }

    /// After the edits of a frame.
    pub(super) fn inline_after_edit(&mut self, text: &str) {
        let selection = !self.selection().is_empty();
        self.inline
            .after_edit(text, self.cursor, self.rev, selection);
    }

    /// Every frame: the suggestion is kept, dropped or asked for.
    pub(super) fn inline_frame(&mut self, ui: &Ui, text: &str, opt: &Options, focused: bool) {
        let line = self.line_range(text, self.line_of(self.cursor));
        let cursor = self.cursor.clamp(line.start, line.end);
        let view = View {
            cursor: self.cursor,
            rev: self.rev,
            language: opt.language,
            focused,
            read_only: opt.read_only,
            selection: !self.selection().is_empty(),
            carets: 1 + self.extras.len(),
            popup: self.inline_blocked_by_popup(),
            line_before: text.get(line.start..cursor).unwrap_or(""),
            line_after: text.get(cursor..line.end).unwrap_or(""),
        };
        self.inline.frame(ui.ctx(), text, &view);
    }

    /// Draws the suggestion shown, after the caret.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn inline_paint(
        &mut self,
        ui: &Ui,
        painter: &egui::Painter,
        text: &str,
        opt: &Options,
        origin: Pos2,
        text_left: f32,
        row: f32,
    ) {
        let Some(shown) = (self.inline)
            .shown_for(self.cursor, self.rev)
            .map(str::to_string)
        else {
            return;
        };
        let t = opt.theme;
        let index = self.line_of(self.cursor);
        if self.folded_at(index).is_some() {
            return;
        }
        let galley = self.galley(ui, text, index, opt);
        let range = self.line_range(text, index);
        let column = column_of(self.line(text, index), self.cursor - range.start);
        let x = text_left
            + galley
                .pos_from_cursor(CCursor::new(self.visual_column(text, index, column)))
                .min
                .x;
        let y = origin.y + self.row_of(index) as f32 * row;
        let ghost = egui::TextFormat {
            font_id: opt.font.clone(),
            color: t.text_secondary,
            italics: true,
            ..Default::default()
        };
        let layout = |s: &str, format: egui::TextFormat| {
            let mut job = egui::text::LayoutJob::default();
            job.append(&display(s), 0.0, format);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        let tail = text.get(self.cursor..range.end).unwrap_or("");
        let tail = (!tail.is_empty())
            .then(|| layout(tail, egui::TextFormat::simple(opt.font.clone(), t.text)));
        // The rest of the real line, hidden where it is: it follows the suggestion.
        if let Some(tail) = &tail {
            let cover = Rect::from_min_size(pos2(x, y), vec2(tail.size().x + 1.0, row));
            painter.rect_filled(cover, 0.0, t.island);
            painter.rect_filled(cover, 0.0, t.caret_row);
        }
        let mut lines = shown.split('\n');
        let first = layout(lines.next().unwrap_or(""), ghost.clone());
        let mut end = pos2(x + first.size().x, y);
        painter.galley(pos2(x, y + (row - first.size().y) / 2.0), first, t.text);
        let rest: Vec<_> = lines.map(|l| layout(l, ghost.clone())).collect();
        if !rest.is_empty() {
            let last_width = rest.last().map_or(0.0, |g| g.size().x);
            let tail_width = tail.as_ref().map_or(0.0, |g| g.size().x);
            let width = rest
                .iter()
                .map(|g| g.size().x)
                .fold(last_width + tail_width, f32::max);
            let top = y + row;
            let block = Rect::from_min_size(
                pos2(text_left - 2.0, top),
                vec2(width + 8.0, rest.len() as f32 * row),
            );
            painter.rect_filled(block, 0.0, t.island);
            painter.rect_stroke(
                block,
                0.0,
                egui::Stroke::new(1.0_f32, t.separator),
                egui::StrokeKind::Outside,
            );
            for (i, galley) in rest.into_iter().enumerate() {
                let line_y = top + i as f32 * row;
                end = pos2(text_left + galley.size().x, line_y);
                painter.galley(
                    pos2(text_left, line_y + (row - galley.size().y) / 2.0),
                    galley,
                    t.text,
                );
            }
        }
        if let Some(tail) = tail {
            painter.galley(
                pos2(end.x, end.y + (row - tail.size().y) / 2.0),
                tail,
                t.text,
            );
        }
    }
}

#[cfg(test)]
#[path = "../../test/editor/inline_tests.rs"]
mod tests;
