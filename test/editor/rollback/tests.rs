use super::*;
use crate::plugins::builtins::git::diff::line_marks;

const HEAD: &str = "1\n2\n3\n4\n5\n6\n";
const NOW: &str = "1\ntwo\n3\n5\n6\nseven\n";

#[test]
fn the_change_at_a_line_is_the_one_over_it_or_deleted_next_to_it() {
    let marks = line_marks(HEAD, NOW);
    assert_eq!(revert_at(&marks, 1).unwrap().lines, 1..2);
    assert_eq!(revert_at(&marks, 5).unwrap().lines, 5..6);
    // Line 4 was deleted between the lines 2 and 3 of now.
    assert_eq!(revert_at(&marks, 3).unwrap().lines, 3..3);
    assert_eq!(revert_at(&marks, 2).unwrap().lines, 3..3);
    assert!(revert_at(&marks, 0).is_none());
}

#[test]
fn a_deletion_is_under_the_pointer_on_the_border_of_two_lines() {
    let marks = line_marks(HEAD, NOW);
    let kind = |line, fraction| mark_at(&marks, line, fraction).map(|m| m.kind);
    assert_eq!(kind(3, 0.1), Some(MarkKind::Deleted));
    assert_eq!(kind(2, 0.9), Some(MarkKind::Deleted));
    assert_eq!(kind(2, 0.5), None);
    assert_eq!(kind(1, 0.5), Some(MarkKind::Modified));
    assert_eq!(kind(5, 0.5), Some(MarkKind::Added));
}

#[test]
fn rollback_lines_is_one_edit_that_undo_takes_back() {
    let marks = line_marks(HEAD, NOW);
    let mut text = NOW.to_string();
    let mut state = EditorState::default();
    state.sync(&text);
    state.rollback_lines(&mut text, &revert_at(&marks, 1).unwrap());
    assert_eq!(text, "1\n2\n3\n5\n6\nseven\n");
    assert_eq!(state.cursor, 2, "the caret goes to the change");
    // The marks of the new text: the other changes go back one by one.
    let marks = line_marks(HEAD, &text);
    state.rollback_lines(&mut text, &revert_at(&marks, 5).unwrap());
    let marks = line_marks(HEAD, &text);
    state.rollback_lines(&mut text, &revert_at(&marks, 3).unwrap());
    assert_eq!(text, HEAD);
    assert!(state.undo(&mut text));
    assert!(state.undo(&mut text));
    assert!(state.undo(&mut text));
    assert_eq!(text, NOW);
}
