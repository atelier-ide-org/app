use super::*;
use serde_json::json;

fn edit(range: Range<usize>, text: &str) -> TextEdit {
    TextEdit {
        range,
        new_text: text.into(),
    }
}

fn fix(at: Option<usize>, edits: Vec<TextEdit>) -> SafeFix {
    SafeFix {
        title: "fix".into(),
        edits,
        at,
    }
}

#[test]
fn only_fix_all_and_preferred_quick_fixes_are_safe() {
    assert!(is_safe(&json!({"kind": "source.fixAll"})));
    assert!(is_safe(&json!({"kind": "source.fixAll.eslint"})));
    assert!(is_safe(&json!({"kind": "quickfix", "isPreferred": true})));
    assert!(!is_safe(&json!({"kind": "quickfix"})));
    assert!(!is_safe(&json!({"kind": "quickfix", "isPreferred": false})));
    assert!(!is_safe(
        &json!({"kind": "refactor.extract", "isPreferred": true})
    ));
    assert!(!is_safe(&json!({"kind": "source.organizeImports"})));
    assert!(!is_safe(&json!({"isPreferred": true})));
}

#[test]
fn safe_fixes_of_an_answer() {
    let uri = "file:///p/a.rs";
    let text = "let x = 1;\nlet y = 2;\n";
    let change = |line: u64| json!({"changes": {uri: [{"range": {"start": {"line": line, "character": 4}, "end": {"line": line, "character": 5}}, "newText": "_v"}]}});
    let answer = json!([
        {"title": "Prefix with _", "kind": "quickfix", "isPreferred": true, "edit": change(1),
         "diagnostics": [{"range": {"start": {"line": 1, "character": 4}, "end": {"line": 1, "character": 5}}}]},
        {"title": "Remove", "kind": "quickfix", "edit": change(0)},
        {"title": "Fix all", "kind": "source.fixAll", "edit": change(0)},
        {"title": "Elsewhere", "kind": "quickfix", "isPreferred": true,
         "edit": {"changes": {"file:///p/b.rs": []}}},
    ]);
    let found = from_server(&answer, uri, text, Some(0));
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].title, "Prefix with _");
    assert_eq!(found[0].at, Some(15));
    assert_eq!(found[0].edits, vec![edit(15..16, "_v")]);
    assert_eq!(found[1].at, None);
}

#[test]
fn fixes_that_touch_are_left_out() {
    let fixes = vec![
        fix(Some(0), vec![edit(0..3, "a")]),
        fix(Some(10), vec![edit(10..12, "b")]),
        // Touches the first.
        fix(Some(2), vec![edit(2..5, "c")]),
        // The fix of the whole file comes first, and wins over the second.
        fix(None, vec![edit(11..11, "d"), edit(20..21, "e")]),
        // Its own edits cross.
        fix(Some(30), vec![edit(30..34, "f"), edit(32..33, "g")]),
        // Same place of insertion as another.
        fix(Some(20), vec![edit(20..20, "h")]),
        fix(Some(40), vec![]),
    ];
    let taken = select(&fixes);
    assert_eq!(
        taken,
        vec![edit(11..11, "d"), edit(20..21, "e"), edit(0..3, "a")]
    );
}
