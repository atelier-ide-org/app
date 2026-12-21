use super::*;
use crate::languages::lsp::path_to_uri;
use serde_json::json;

fn edit(range: std::ops::Range<usize>, new_text: &str) -> TextEdit {
    TextEdit {
        range,
        new_text: new_text.into(),
    }
}

fn range(sl: u64, sc: u64, el: u64, ec: u64) -> Value {
    json!({"start": {"line": sl, "character": sc}, "end": {"line": el, "character": ec}})
}

/// A reader over files kept in memory.
fn files(list: &[(&Path, &str)]) -> impl FnMut(&Path) -> Option<String> + use<> {
    // Paths are compared by their parts: `C:/a` and `C:\\a` are the same file.
    let list: Vec<(PathBuf, String)> = list
        .iter()
        .map(|(p, t)| (p.to_path_buf(), t.to_string()))
        .collect();
    move |path: &Path| list.iter().find(|(p, _)| p == path).map(|(_, t)| t.clone())
}

fn here(name: &str) -> PathBuf {
    std::env::temp_dir()
        .join("atelier-workspace-edit")
        .join(name)
}

#[test]
fn edits_are_made_from_the_end_whatever_their_order() {
    let text = "let a = 1;\nlet b = a;\n";
    let edits = [edit(15..16, "x"), edit(4..5, "x")];
    assert_eq!(
        apply_text_edits(text, &edits).unwrap(),
        "let x = 1;\nlet b = x;\n"
    );
}

#[test]
fn inserts_at_the_same_place_keep_the_order_of_the_server() {
    let edits = [edit(0..0, "a"), edit(0..0, "b")];
    assert_eq!(apply_text_edits("!", &edits).unwrap(), "ab!");
}

#[test]
fn overlapping_edits_are_refused() {
    let edits = [edit(0..4, "x"), edit(2..6, "y")];
    assert!(apply_text_edits("abcdefgh", &edits).is_err());
    assert!(apply_text_edits("abc", &[edit(2..9, "y")]).is_err());
}

#[test]
fn text_edits_count_utf16_columns() {
    let text = "é = 1\n";
    let edits = text_edits(&json!([{"range": range(0, 4, 0, 5), "newText": "2"}]), text);
    assert_eq!(edits, vec![edit(5..6, "2")]);
}

#[test]
fn changes_by_address_edit_each_file() {
    let (a, b) = (here("a.rs"), here("b.rs"));
    let edit_value = json!({"changes": {
        path_to_uri(&a): [{"range": range(0, 0, 0, 3), "newText": "pub fn"}],
        path_to_uri(&b): [{"range": range(1, 0, 1, 0), "newText": "// b\n"}],
    }});
    let mut read = files(&[(&a, "fn a() {}\n"), (&b, "x\ny\n")]);
    let mut plan = plan(&edit_value, &mut read).unwrap();
    plan.sort_by_key(|o| format!("{o:?}"));
    assert_eq!(plan.len(), 2);
    assert!(plan.contains(&Operation::Edit {
        path: a.clone(),
        edits: vec![edit(0..2, "pub fn")]
    }));
    assert!(plan.contains(&Operation::Edit {
        path: b.clone(),
        edits: vec![edit(2..2, "// b\n")]
    }));
}

#[test]
fn a_created_file_is_edited_from_empty() {
    let new = here("New.java");
    let edit_value = json!({"documentChanges": [
        {"kind": "create", "uri": path_to_uri(&new), "options": {"ignoreIfExists": true}},
        {"textDocument": {"uri": path_to_uri(&new), "version": null},
         "edits": [{"range": range(0, 0, 0, 0), "newText": "class New {}\n"}]},
    ]});
    let mut read = files(&[]);
    let plan = plan(&edit_value, &mut read).unwrap();
    assert_eq!(
        plan,
        vec![
            Operation::Create {
                path: new.clone(),
                overwrite: false,
                ignore_if_exists: true
            },
            Operation::Edit {
                path: new,
                edits: vec![edit(0..0, "class New {}\n")]
            },
        ]
    );
}

#[test]
fn a_renamed_file_keeps_its_text_for_the_edits_after() {
    let (old, new) = (here("Old.java"), here("Renamed.java"));
    let edit_value = json!({"documentChanges": [
        {"kind": "rename", "oldUri": path_to_uri(&old), "newUri": path_to_uri(&new)},
        {"textDocument": {"uri": path_to_uri(&new), "version": 1},
         "edits": [{"range": range(0, 6, 0, 9), "newText": "Renamed"}]},
        {"kind": "delete", "uri": path_to_uri(&here("gone")), "options": {"recursive": true}},
    ]});
    let mut read = files(&[(&old, "class Old {}\n")]);
    let plan = plan(&edit_value, &mut read).unwrap();
    assert_eq!(plan.len(), 3);
    assert_eq!(
        plan[1],
        Operation::Edit {
            path: new,
            edits: vec![edit(6..9, "Renamed")]
        }
    );
    assert!(matches!(
        plan[2],
        Operation::Delete {
            recursive: true,
            ignore_if_not_exists: false,
            ..
        }
    ));
}

#[test]
fn a_file_edited_twice_is_read_as_the_first_edit_left_it() {
    let a = here("twice.ts");
    let uri = path_to_uri(&a);
    let edit_value = json!({"documentChanges": [
        {"textDocument": {"uri": uri}, "edits": [{"range": range(0, 0, 0, 0), "newText": "ab\n"}]},
        {"textDocument": {"uri": uri}, "edits": [{"range": range(1, 0, 1, 1), "newText": "Y"}]},
    ]});
    let mut read = files(&[(&a, "x\n")]);
    let plan = plan(&edit_value, &mut read).unwrap();
    // The second edit is on the line the first one pushed down.
    assert_eq!(
        plan[1],
        Operation::Edit {
            path: a,
            edits: vec![edit(3..4, "Y")]
        }
    );
}

#[test]
fn a_file_that_cannot_be_read_stops_the_plan() {
    let edit_value = json!({"changes": {
        path_to_uri(&here("missing.rs")): [{"range": range(0, 0, 0, 0), "newText": "x"}],
    }});
    let mut read = files(&[]);
    assert!(plan(&edit_value, &mut read).is_err());
}
