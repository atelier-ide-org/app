use super::*;
use crate::languages::lsp::{self, convert::workspace_edit};
use serde_json::json;

fn temp(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("atelier-open-texts-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn an_open_file_is_read_in_its_document_and_the_others_on_disk() {
    let dir = temp("read");
    let open = dir.join("open.ts");
    let closed = dir.join("closed.ts");
    std::fs::write(&open, "on disk").unwrap();
    std::fs::write(&closed, "closed").unwrap();
    set(&open, "in the editor");
    assert_eq!(read(&open).as_deref(), Some("in the editor"));
    // The same file under another form of its path.
    let other_form = PathBuf::from(format!(r"\\?\{}", open.display()));
    if cfg!(windows) {
        assert_eq!(read(&other_form).as_deref(), Some("in the editor"));
    }
    assert_eq!(read(&closed).as_deref(), Some("closed"));
    remove(&open);
    assert_eq!(read(&open).as_deref(), Some("on disk"));
    assert_eq!(read(&dir.join("missing.ts")), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_documents_given_each_frame_are_taken_when_they_change() {
    let dir = temp("publish");
    let a = dir.join("a.rs");
    let b = dir.join("b.rs");
    let given = dir.join("given.rs");
    set(&given, "by a test");
    assert_eq!(
        publish(1, [(a.as_path(), 1, "a"), (b.as_path(), 1, "b")]),
        [0, 1]
    );
    // Nothing changed: nothing is taken again.
    assert!(publish(1, [(a.as_path(), 1, "a"), (b.as_path(), 1, "b")]).is_empty());
    // `b` changed; `a` was closed.
    assert_eq!(publish(1, [(b.as_path(), 2, "b2")]), [0]);
    assert_eq!(get(&b).as_deref().map(String::as_str), Some("b2"));
    assert_eq!(get(&a), None);
    // What was not given by this owner stays.
    assert_eq!(
        get(&given).as_deref().map(String::as_str),
        Some("by a test")
    );
    remove(&given);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The places a language server gives in another file count in its open document's text: the
/// server was given that text, not the one on disk.
#[test]
fn the_edits_of_a_server_in_an_open_file_are_counted_in_its_text() {
    let dir = temp("server");
    let other = dir.join("other.rs");
    std::fs::write(&other, "fn a() {}\n").unwrap();
    // One line more in the editor, with a letter of two bytes.
    let unsaved = "// é\nfn a() {}\n";
    set(&other, unsaved);
    let edit = json!({
        "changes": {
            lsp::path_to_uri(&other): [{
                "range": {"start": {"line": 1, "character": 3}, "end": {"line": 1, "character": 4}},
                "newText": "b"
            }]
        }
    });
    let files = workspace_edit(&edit, "file:///elsewhere.rs", "");
    remove(&other);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].edits[0].range, 9..10);
    assert_eq!(&unsaved[9..10], "a");
    let _ = std::fs::remove_dir_all(&dir);
}
