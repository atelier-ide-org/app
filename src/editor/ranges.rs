//! Edits made at their places in an open document, rather than by replacing its whole text: the
//! changes a language server sends for a file open in the editor (`workspace/applyEdit`), and
//! the ones a rename makes in the other open files. They undo in one step; the caret, the folded
//! regions and the marks of the text after an edit move with it.

use super::EditorState;
use crate::languages::TextEdit;

/// The edits that can be made one by one from the end of the text to its start: inside the text,
/// on boundaries of characters, the ones overlapping an edit after them left out. At the same
/// place, the order given is kept (made last first, so they read in that order).
pub fn in_order(text: &str, edits: &[TextEdit]) -> Vec<TextEdit> {
    let mut sorted: Vec<(usize, &TextEdit)> = edits.iter().enumerate().collect();
    sorted.sort_by_key(|(i, e)| (e.range.start, e.range.end, *i));
    let mut out: Vec<TextEdit> = Vec::with_capacity(sorted.len());
    let mut limit = text.len();
    for (_, edit) in sorted.into_iter().rev() {
        let range = &edit.range;
        if range.start > range.end
            || range.end > limit
            || !text.is_char_boundary(range.start)
            || !text.is_char_boundary(range.end)
        {
            continue;
        }
        limit = range.start;
        out.push(edit.clone());
    }
    out
}

/// Where an offset of the text is once the edits are made: after an edit before it, moved by
/// what the edit added or removed; inside one that replaces text, at its end.
/// An insertion at the offset leaves it before what is inserted. `edits` do not overlap.
pub fn moved_offset(offset: usize, edits: &[TextEdit]) -> usize {
    let delta = |e: &TextEdit| e.new_text.len() as isize - e.range.len() as isize;
    // What the edits wholly before a place add or remove.
    let shift_before = |at: usize, inserting_there: bool| -> isize {
        edits
            .iter()
            .filter(|e| {
                e.range.end < at || (e.range.end == at && (inserting_there || !e.range.is_empty()))
            })
            .map(delta)
            .sum()
    };
    if let Some(around) = edits
        .iter()
        .find(|e| e.range.start < offset && offset < e.range.end)
    {
        let start = around.range.start as isize + shift_before(around.range.start, true);
        return (start.max(0) as usize) + around.new_text.len();
    }
    (offset as isize + shift_before(offset, false)).max(0) as usize
}

impl EditorState {
    /// Makes edits of the text at their places, as one change undone in one step. Whether the
    /// text changed.
    pub fn apply_ranges(&mut self, text: &mut String, edits: &[TextEdit]) -> bool {
        self.sync(text);
        let ordered = in_order(text, edits);
        let ordered: Vec<TextEdit> = ordered
            .into_iter()
            .filter(|e| text[e.range.clone()] != *e.new_text)
            .collect();
        if ordered.is_empty() {
            return false;
        }
        let (cursor, anchor) = (
            moved_offset(self.cursor, &ordered),
            moved_offset(self.anchor, &ordered),
        );
        let scroll = self.scroll_to_cursor;
        self.next_group += 1;
        let previous = std::mem::replace(&mut self.group, self.next_group);
        // From the end of the text: the ranges still to come stay true.
        for edit in &ordered {
            self.replace(text, edit.range.clone(), &edit.new_text, false);
        }
        self.group = previous;
        self.cursor = self.clamp(text, cursor);
        self.anchor = self.clamp(text, anchor);
        // The view stays where it was: the change may be far from what is being read.
        self.scroll_to_cursor = scroll;
        true
    }
}

#[cfg(test)]
#[path = "../../test/editor/ranges/tests.rs"]
mod tests;
