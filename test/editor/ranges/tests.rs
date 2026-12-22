use super::*;

fn edit(start: usize, end: usize, new_text: &str) -> TextEdit {
    TextEdit {
        range: start..end,
        new_text: new_text.to_string(),
    }
}

fn state(text: &str) -> EditorState {
    let mut state = EditorState::default();
    state.sync(text);
    state
}

#[test]
fn edits_are_made_from_the_end_and_overlaps_are_left_out() {
    let text = "let a = b;";
    let edits = vec![
        edit(4, 5, "x"),
        edit(8, 9, "y"),
        edit(4, 9, "z"),
        edit(20, 21, "w"),
    ];
    let ordered = in_order(text, &edits);
    // From the end; the one past the text and the one over the others go.
    assert_eq!(ordered, vec![edit(8, 9, "y"), edit(4, 5, "x")]);
    // Not on a boundary of a character.
    assert!(in_order("é", &[edit(1, 2, "e")]).is_empty());
}

#[test]
fn insertions_at_one_place_keep_their_order() {
    let mut text = "ab".to_string();
    let mut s = state(&text);
    assert!(s.apply_ranges(&mut text, &[edit(1, 1, "1"), edit(1, 1, "2")]));
    assert_eq!(text, "a12b");
}

#[test]
fn an_offset_moves_with_the_edits_before_it() {
    let edits = [edit(0, 1, "xyz"), edit(5, 6, "")];
    // Before every edit, after the first, after both.
    assert_eq!(moved_offset(0, &edits), 0);
    assert_eq!(moved_offset(3, &edits), 5);
    assert_eq!(moved_offset(8, &edits), 9);
    // Right after a replaced text: after the new one.
    assert_eq!(moved_offset(1, &edits), 3);
    // Inside a replaced text: at the end of the new one.
    assert_eq!(moved_offset(1, &[edit(0, 4, "ab")]), 2);
    // An insertion at the offset leaves it before what is inserted.
    assert_eq!(moved_offset(2, &[edit(2, 2, "inserted")]), 2);
    assert_eq!(moved_offset(3, &[edit(2, 2, "inserted")]), 11);
}

#[test]
fn edits_of_an_open_document_undo_in_one_step_and_the_caret_follows() {
    let original = "fn a() {}\nfn b() { a(); }\n";
    let mut text = original.to_string();
    let mut s = state(&text);
    // The caret on `b`.
    s.select(13, 13);
    let changed = s.apply_ranges(&mut text, &[edit(3, 4, "first"), edit(19, 20, "first")]);
    assert!(changed);
    assert_eq!(text, "fn first() {}\nfn b() { first(); }\n");
    assert_eq!((s.cursor, s.anchor), (17, 17));
    assert_eq!(&text[17..18], "b");
    assert!(s.undo(&mut text));
    assert_eq!(text, original);
    assert!(!s.undo(&mut text), "one step");
    assert!(s.redo(&mut text));
    assert_eq!(text, "fn first() {}\nfn b() { first(); }\n");
}

#[test]
fn edits_that_change_nothing_are_no_change() {
    let mut text = "same".to_string();
    let mut s = state(&text);
    assert!(!s.apply_ranges(&mut text, &[edit(0, 4, "same")]));
    assert!(!s.apply_ranges(&mut text, &[]));
    assert!(!s.undo(&mut text));
}
