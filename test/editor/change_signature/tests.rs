use super::*;
use crate::languages::lsp::workspace::apply_text_edits;

#[test]
fn the_usages_of_this_document_and_of_another_file_are_changed_once() {
    let dir = std::env::temp_dir().join(format!("atelier-change-signature-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("use.js");
    let other_text = "import { greet } from './greet';\ngreet('Ada', '!');\n";
    std::fs::write(&other, other_text).unwrap();

    let current =
        "export function greet(name, mark) {\n  return name + mark;\n}\ngreet('Bob', '?');\n";
    let declaration = declaration_at(current, 17, Grammar::JavaScript).unwrap();
    let plan = Plan {
        name: "greet".into(),
        parameters: vec![
            NewParameter {
                origin: Some(1),
                text: "mark".into(),
                value: String::new(),
            },
            NewParameter {
                origin: Some(0),
                text: "name".into(),
                value: String::new(),
            },
        ],
    };
    let call_here = current.rfind("greet").unwrap();
    let usages = vec![
        Location::in_text(None, current, call_here..call_here + 5),
        // Found twice: changed once.
        Location::in_text(None, current, call_here..call_here + 5),
        // The declaration itself is not a call.
        Location::in_text(None, current, 16..21),
        Location::in_text(Some(other.clone()), other_text, 9..14),
        Location::in_text(Some(other.clone()), other_text, 33..38),
    ];
    let (files, calls) = local_edits(
        &declaration,
        &None,
        current,
        current,
        &usages,
        &plan,
        &|p| std::fs::read_to_string(p).ok(),
    );
    assert_eq!(calls, 1 + 1);
    let here = files.iter().find(|f| f.path.is_none()).unwrap();
    assert_eq!(
        apply_text_edits(current, &here.edits).unwrap(),
        "export function greet(mark, name) {\n  return name + mark;\n}\ngreet('?', 'Bob');\n"
    );
    let there = files.iter().find(|f| f.path.is_some()).unwrap();
    assert_eq!(
        apply_text_edits(other_text, &there.edits).unwrap(),
        "import { greet } from './greet';\ngreet('!', 'Ada');\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn kept(origin: usize, text: &str) -> NewParameter {
    NewParameter {
        origin: Some(origin),
        text: text.into(),
        value: String::new(),
    }
}

/// The text of the open documents, the disk for the other files.
fn reader(open: Vec<(PathBuf, String)>) -> impl Fn(&Path) -> Option<String> {
    move |path| {
        open.iter()
            .find(|(p, _)| p == path)
            .map(|(_, t)| t.clone())
            .or_else(|| std::fs::read_to_string(path).ok())
    }
}

/// A file open with changes not saved has its calls changed in its editor's text: the places the
/// language gives are counted in that text, and so are the edits.
#[test]
fn the_calls_of_an_open_file_change_in_its_unsaved_text() {
    let dir = std::env::temp_dir().join(format!(
        "atelier-change-signature-open-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let other = dir.join("use.ts");
    std::fs::write(
        &other,
        "import { greet } from './greet';\ngreet('Ada', '!');\n",
    )
    .unwrap();
    let unsaved = "import { greet } from './greet';\nconst who = 'Ada';\n\ngreet(who, '?');\n";

    let current = "export function greet(name: string, mark: string) {\n  return name + mark;\n}\n";
    let declaration = declaration_at(current, 17, Grammar::TypeScript).unwrap();
    let plan = Plan {
        name: "greet".into(),
        parameters: vec![
            kept(0, "name: string"),
            kept(1, "mark: string"),
            NewParameter {
                origin: None,
                text: "loud: boolean".into(),
                value: "false".into(),
            },
        ],
    };
    let call = unsaved.rfind("greet").unwrap();
    let usages = vec![
        Location::in_text(Some(other.clone()), unsaved, 9..14),
        Location::in_text(Some(other.clone()), unsaved, call..call + 5),
    ];
    let read = reader(vec![(other.clone(), unsaved.to_string())]);
    let (files, calls) = local_edits(&declaration, &None, current, current, &usages, &plan, &read);
    assert_eq!(calls, 1);
    let there = files.iter().find(|f| f.path.is_some()).unwrap();
    assert_eq!(
        apply_text_edits(unsaved, &there.edits).unwrap(),
        "import { greet } from './greet';\nconst who = 'Ada';\n\ngreet(who, '?', false);\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A Rust function declared in another open file with changes not saved: its declaration, the
/// calls of this document and those of a third open file change in the editors' texts.
#[test]
fn a_rust_function_of_an_open_file_changes_in_its_unsaved_text() {
    let dir = std::env::temp_dir().join(format!(
        "atelier-change-signature-rust-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let lib = dir.join("lib.rs");
    std::fs::write(&lib, "pub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n").unwrap();
    let lib_unsaved = "// not saved\npub fn add(a: i32, b: i32) -> i32 {\n    a + b\n}\n";
    let util = dir.join("util.rs");
    std::fs::write(&util, "fn twice() -> i32 {\n    add(2, 2) * 2\n}\n").unwrap();
    let util_unsaved = "fn twice() -> i32 {\n    let x = 3;\n    add(x, 4) * 2\n}\n";

    let current = "fn main() {\n    let total = add(1, 2);\n}\n";
    let at = lib_unsaved.find("add").unwrap();
    let declaration = declaration_at(lib_unsaved, at, Grammar::Rust).unwrap();
    let plan = Plan {
        name: "add".into(),
        parameters: vec![kept(1, "b: i32"), kept(0, "a: i32")],
    };
    let here = current.find("add").unwrap();
    let there = util_unsaved.find("add").unwrap();
    let usages = vec![
        // The declaration itself is not a call.
        Location::in_text(Some(lib.clone()), lib_unsaved, at..at + 3),
        Location::in_text(None, current, here..here + 3),
        Location::in_text(Some(util.clone()), util_unsaved, there..there + 3),
    ];
    let read = reader(vec![
        (lib.clone(), lib_unsaved.to_string()),
        (util.clone(), util_unsaved.to_string()),
    ]);
    let (files, calls) = local_edits(
        &declaration,
        &Some(lib.clone()),
        lib_unsaved,
        current,
        &usages,
        &plan,
        &read,
    );
    assert_eq!(calls, 2);
    let of = |path: Option<&PathBuf>| {
        files
            .iter()
            .find(|f| f.path.as_ref() == path)
            .unwrap()
            .edits
            .clone()
    };
    assert_eq!(
        apply_text_edits(lib_unsaved, &of(Some(&lib))).unwrap(),
        "// not saved\npub fn add(b: i32, a: i32) -> i32 {\n    a + b\n}\n"
    );
    assert_eq!(
        apply_text_edits(current, &of(None)).unwrap(),
        "fn main() {\n    let total = add(2, 1);\n}\n"
    );
    assert_eq!(
        apply_text_edits(util_unsaved, &of(Some(&util))).unwrap(),
        "fn twice() -> i32 {\n    let x = 3;\n    add(4, x) * 2\n}\n"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
