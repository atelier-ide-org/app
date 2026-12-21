use super::*;
use crate::languages::lsp::workspace::apply_text_edits;

#[test]
fn the_usages_of_this_document_and_of_another_file_are_changed_once() {
    let dir = std::env::temp_dir().join(format!("atelier-change-signature-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let other = dir.join("use.js");
    let other_text = "import { greet } from './greet';\ngreet('Ada', '!');\n";
    fs::write(&other, other_text).unwrap();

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
    let (files, calls) = local_edits(&declaration, &None, current, current, &usages, &plan);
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
    let _ = fs::remove_dir_all(&dir);
}
