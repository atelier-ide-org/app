use super::*;

#[test]
fn side_by_side_pairs_replaced_lines() {
    let rows = side_by_side("a\nb\nc\n", "a\nB\nc\nd\n", None);
    let kinds: Vec<_> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [
            RowKind::Equal,
            RowKind::Changed,
            RowKind::Equal,
            RowKind::Inserted
        ]
    );
    assert_eq!(rows[1].old, Some((2, "b".into())));
    assert_eq!(rows[1].new, Some((2, "B".into())));
    assert_eq!(rows[3].new, Some((4, "d".into())));
    assert_eq!(change_starts(&rows), [1, 3]);
}

#[test]
fn unified_lists_deletions_before_insertions() {
    let rows = unified("x\ny\n", "X\nY\n", None);
    let kinds: Vec<_> = rows.iter().map(|r| r.kind).collect();
    assert_eq!(
        kinds,
        [
            RowKind::Deleted,
            RowKind::Deleted,
            RowKind::Inserted,
            RowKind::Inserted
        ]
    );
}

#[test]
fn unchanged_lines_are_folded() {
    let old: String = (1..=20).map(|i| format!("{i}\n")).collect();
    let new = old.replace("10\n", "dix\n");
    let rows = side_by_side(&old, &new, Some(2));
    assert_eq!(rows.first().unwrap().kind, RowKind::Fold);
    assert_eq!(rows.first().unwrap().hidden, 7);
    assert_eq!(rows.last().unwrap().hidden, 8);
    assert_eq!(rows.len(), 7);
}

/// The line, kind and old text of each mark, without what puts it back.
fn shown(marks: &[LineMark]) -> Vec<(usize, MarkKind, Option<&str>)> {
    marks
        .iter()
        .map(|m| (m.line, m.kind, m.before.as_deref()))
        .collect()
}

#[test]
fn gutter_marks_ignore_line_endings() {
    let marks = line_marks("a\r\nb\r\nc\r\n", "a\nB\nc\nnew\n");
    assert_eq!(
        shown(&marks),
        [
            (1, MarkKind::Modified, Some("b")),
            (3, MarkKind::Added, None)
        ]
    );
    let marks = line_marks("a\nb\n", "a\n");
    assert_eq!(shown(&marks), [(1, MarkKind::Deleted, Some("b"))]);
}

/// Puts back the block of each mark, the last first: the old text comes back.
fn revert_all(new: &str, marks: &[LineMark]) -> String {
    let mut blocks: Vec<Revert> = Vec::new();
    for mark in marks {
        let revert = mark.revert.as_deref().expect("every mark can be put back");
        if blocks.last() != Some(revert) {
            blocks.push(revert.clone());
        }
    }
    let mut doc = new.to_string();
    for block in blocks.iter().rev() {
        let (range, text) = block.edit(&doc);
        doc.replace_range(range, &text);
    }
    doc
}

#[test]
fn every_block_of_the_gutter_can_be_put_back() {
    let cases = [
        ("a\nb\nc\n", "a\nB\nc\nd\n"),
        ("a\nb\nc\n", "a\nc\n"),
        ("a\nb\nc\n", "x\na\nb\nc\n"),
        ("a\nb\nc\n", "a\nb\nc"),
        ("a\nb\nc", "a\nb\nc\nd"),
        ("a\nb\nc", "a\nb\n"),
        ("a\nb\n", ""),
        ("", "a\nb\n"),
        ("1\n2\n3\n4\n5\n6\n", "1\ntwo\n3\n5\n6\nseven\n"),
    ];
    for (old, new) in cases {
        let marks = line_marks(old, new);
        assert_eq!(revert_all(new, &marks), old, "{old:?} -> {new:?}");
    }
}

#[test]
fn one_block_is_put_back_alone() {
    let new = "1\ntwo\n3\n5\n6\n";
    let marks = line_marks("1\n2\n3\n4\n5\n6\n", new);
    let deleted = marks
        .iter()
        .find(|m| m.kind == MarkKind::Deleted)
        .and_then(|m| m.revert.clone())
        .unwrap();
    assert_eq!(deleted.lines, 3..3);
    let (range, text) = deleted.edit(new);
    let mut doc = new.to_string();
    doc.replace_range(range, &text);
    assert_eq!(doc, "1\ntwo\n3\n4\n5\n6\n");
    // A document with Windows line ends gets them back.
    let (range, text) = deleted.edit("1\r\ntwo\r\n3\r\n5\r\n6\r\n");
    assert_eq!((range, text.as_str()), (11..11, "4\r\n"));
}

#[test]
fn hunks_join_a_deletion_and_the_insertion_after_it() {
    let hunks = hunks("a\nb\nc\nd\n", "a\nB\nc\nd\ne\n");
    assert_eq!(hunks.len(), 2);
    assert_eq!((hunks[0].old.clone(), hunks[0].new.clone()), (1..2, 1..2));
    assert_eq!(
        (hunks[0].before.as_str(), hunks[0].after.as_str()),
        ("b\n", "B\n")
    );
    assert_eq!((hunks[1].old.clone(), hunks[1].new.clone()), (4..4, 4..5));
    assert_eq!(hunks[1].after, "e\n");
}

#[test]
fn apply_takes_only_the_chosen_hunks() {
    let old = "1\n2\n3\n4\n5\n";
    let new = "1\ntwo\n3\n5\nsix\n";
    let all = hunks(old, new);
    assert_eq!(all.len(), 3);
    assert_eq!(apply(old, new, |_| true), new);
    assert_eq!(apply(old, new, |_| false), old);
    let first = all[0].key();
    assert_eq!(apply(old, new, |h| h.key() == first), "1\ntwo\n3\n4\n5\n");
    let last = all[2].key();
    assert_eq!(apply(old, new, |h| h.key() != last), "1\ntwo\n3\n5\n");
}

#[test]
fn apply_keeps_the_line_ends_of_the_old_text() {
    let old = "a\r\nb\r\nc\r\n";
    let new = "a\nB\nc\nd\n";
    let all = hunks(old, new);
    let first = all[0].key();
    assert_eq!(apply(old, new, |h| h.key() == first), "a\r\nB\r\nc\r\n");
    assert_eq!(apply("", "x\r\ny\r\n", |_| true), "x\r\ny\r\n");
}

#[test]
fn the_key_of_a_hunk_does_not_change_when_another_one_does() {
    let old = "1\n2\n3\n4\n5\n";
    let before = hunks(old, "1\ntwo\n3\n4\nfive\n");
    let after = hunks(old, "one\n1\ntwo\n3\n4\nfive\n");
    assert_eq!(before[0].key(), after[1].key());
    assert_eq!(before[1].key(), after[2].key());
}
