use super::*;

fn attachment(kind: AttachmentKind, path: &str, content: &str) -> Attachment {
    Attachment {
        kind,
        path: path.into(),
        language: "rust".into(),
        lines: None,
        content: content.into(),
    }
}

/// The system prompt starts the same whatever is attached, and lists the attachments in a fixed
/// order with their paths and languages: the prefix the providers cache stays the same.
#[test]
fn the_system_prompt_is_stable() {
    let bare = system_prompt("atelier", &[]);
    assert!(bare.contains("Atelier"));
    assert!(bare.contains("\"atelier\""));
    let mut selection = attachment(AttachmentKind::Selection, "src/main.rs", "let a = 1;\n");
    selection.lines = Some((2, 3));
    let attachments = vec![
        attachment(
            AttachmentKind::Problems,
            "src/main.rs",
            "line 2: error: bad",
        ),
        selection,
        attachment(AttachmentKind::Added, "src/lib.rs", "pub fn lib() {}"),
        attachment(AttachmentKind::File, "src/main.rs", "fn main() {}\n"),
    ];
    let full = system_prompt("atelier", &attachments);
    assert!(full.starts_with(&bare), "the instructions first");
    let mut reversed = attachments.clone();
    reversed.reverse();
    assert_eq!(
        system_prompt("atelier", &reversed),
        full,
        "in a fixed order"
    );
    let file = full
        .find(
            "<current_file path=\"src/main.rs\" language=\"rust\">\nfn main() {}\n</current_file>",
        )
        .expect("the current file, its path and language");
    let added = full
        .find("<file path=\"src/lib.rs\"")
        .expect("the file added");
    let lines = full
        .find("<selection path=\"src/main.rs\" language=\"rust\" lines=\"2-3\">\nlet a = 1;\n</selection>")
        .expect("the selection and its lines");
    let problems = full
        .find("<problems path=\"src/main.rs\"")
        .expect("the problems");
    assert!(file < added && added < lines && lines < problems);
}

#[test]
fn big_attachments_are_cut() {
    assert_eq!(truncate("ab", 3), "ab");
    let cut = truncate("abcdéf", 3);
    assert!(cut.starts_with("abc\n[… cut: 3 more characters"), "{cut}");
}

#[test]
fn lines_of_a_range() {
    let text = "a\nb\nc\n";
    assert_eq!(
        lines_of(text, &(2..4)),
        (2, 2),
        "a whole line, its end included"
    );
    assert_eq!(lines_of(text, &(0..5)), (1, 3));
    assert_eq!(lines_of(text, &(2..2)), (2, 2));
}

/// The function around the caret, from its head to its closing brace: blocks inside it are not
/// functions, braces in strings and comments do not count.
#[test]
fn the_function_at_the_caret_is_found_by_its_braces() {
    let text = "use x;\n\nfn one() {\n    let a = 1;\n    if a > 0 {\n        go();\n    }\n}\n\nfn two() {}\n";
    let at = text.find("go()").unwrap();
    let range = enclosing_function(text, "rust", at).unwrap();
    assert_eq!(
        &text[range],
        "fn one() {\n    let a = 1;\n    if a > 0 {\n        go();\n    }\n}"
    );
    assert_eq!(
        enclosing_function(text, "rust", 2),
        None,
        "outside any function"
    );

    let c = "void f(int a,\n       int b)\n{\n    return;\n}\n";
    let range = enclosing_function(c, "c", c.find("return").unwrap()).unwrap();
    assert_eq!(&c[range], "void f(int a,\n       int b)\n{\n    return;\n}");

    let strings = "fn a() {\n    let s = \"}\"; // {\n    x();\n}\n";
    let range = enclosing_function(strings, "rust", strings.find("x()").unwrap()).unwrap();
    assert_eq!(&strings[range], strings.trim_end());
}

#[test]
fn a_python_function_is_found_by_its_indentation() {
    let text = "import os\n\ndef f(a):\n    b = a\n\n    return b\n\nprint(f(1))\n";
    let range = enclosing_function(text, "python", text.find("return").unwrap()).unwrap();
    assert_eq!(&text[range], "def f(a):\n    b = a\n\n    return b");
    assert_eq!(
        enclosing_function(text, "python", text.find("print").unwrap()),
        None
    );
}

/// An action takes the selection, else the function at the caret, else the lines around it.
#[test]
fn actions_pick_their_code() {
    let text = "fn a() {\n    x();\n}\n";
    assert_eq!(pick(text, "rust", 3..4), (3..4, Scope::Selection));
    let at = text.find("x()").unwrap();
    assert_eq!(
        pick(text, "rust", at..at),
        (0..text.len() - 1, Scope::Function)
    );
    assert_eq!(
        pick(text, "rust", 8..9).1,
        Scope::Function,
        "white space alone"
    );
    let lines: String = (0..30).map(|i| format!("l{i}\n")).collect();
    let at = lines.find("l15").unwrap();
    let (range, scope) = pick(&lines, "text", at..at);
    assert_eq!(scope, Scope::Lines);
    assert_eq!(
        lines_of(&lines, &range),
        (6, 26),
        "ten lines before and after"
    );
}

#[test]
fn action_prompts_hold_the_code_and_the_problems() {
    let code = Code {
        path: "src/a.rs".into(),
        language: "rust".into(),
        text: "fn x() {}\n".into(),
        lines: (3, 3),
        scope: Scope::Function,
    };
    let problem = crate::plugins::builtin::Problem {
        path: "src/a.rs".into(),
        line: 2,
        column: 0,
        length: 1,
        severity: 1,
        message: "bad".into(),
        source: "rustc".into(),
    };
    assert_eq!(problem_line(&problem), "line 3: error: bad (rustc)");
    let prompt = action_prompt(Action::Fix, &code, &[problem_line(&problem)], None);
    assert!(prompt.contains("src/a.rs"));
    assert!(prompt.contains("```rust\nfn x() {}\n```"), "{prompt}");
    assert!(prompt.ends_with("- line 3: error: bad (rustc)"));
    let prompt = action_prompt(Action::Translate, &code, &[], Some("Go"));
    assert!(prompt.contains("Go"));
}

/// Each action has a command of the plugin, and an action of the keymap that runs it.
#[test]
fn actions_are_commands_and_keymap_actions() {
    for action in Action::ALL {
        assert_eq!(Action::from_id(action.id()), Some(action));
        assert_eq!(
            crate::keymap::command_action(super::super::PLUGIN, action.id()),
            Some(action.id())
        );
    }
}
