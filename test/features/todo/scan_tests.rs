use super::*;
use crate::features::todo::patterns::{Pattern, compile, defaults};

/// IntelliJ's patterns: the tests do not read those of the user.
fn todos_in(text: &str, syntax: Syntax) -> Vec<Todo> {
    todos_matching(text, syntax, &compile(&defaults()))
}

fn found(name: &str, text: &str) -> Vec<(usize, String)> {
    let syntax = syntax(Path::new(name)).expect("a known language");
    todos_in(text, syntax)
        .into_iter()
        .map(|t| (t.line, t.text))
        .collect()
}

#[test]
fn todos_are_found_in_line_and_block_comments_only() {
    let text = "fn main() {
    // TODO: split this function
    let todo = \"// TODO not a comment\";
    todo!();
    /* FIXME: the
       todo of a block */
}
";
    assert_eq!(
        found("main.rs", text),
        vec![
            (1, "TODO: split this function".to_string()),
            (4, "FIXME: the".to_string()),
            (5, "todo of a block".to_string()),
        ]
    );
}

#[test]
fn todo_must_be_a_whole_word() {
    assert!(found("a.js", "// todos and TODOLIST and fixmes\n").is_empty());
    assert_eq!(
        found("a.js", "x(); // a todo.\n"),
        vec![(0, "todo.".to_string())]
    );
}

#[test]
fn one_todo_per_line_with_its_position() {
    let syntax = syntax(Path::new("a.ts")).unwrap();
    let todos = todos_in("const é = 1; // TODO and FIXME\n", syntax);
    assert_eq!(todos.len(), 1);
    let todo = &todos[0];
    assert_eq!((todo.line, todo.column, todo.length), (0, 16, 4));
    assert!(!todo.fixme);
    assert!(todos_in("// fixme: now\n", syntax)[0].fixme);
}

#[test]
fn each_language_has_its_comments() {
    assert_eq!(
        found("run.py", "x = '# TODO no'  # TODO yes\n"),
        vec![(0, "TODO yes".to_string())]
    );
    assert_eq!(
        found("build.sh", "echo $# ${#a} # FIXME later\n"),
        vec![(0, "FIXME later".to_string())]
    );
    assert_eq!(
        found("page.html", "<p>TODO</p><!-- TODO: title -->\n"),
        vec![(0, "TODO: title".to_string())]
    );
    assert_eq!(
        found("query.sql", "SELECT 'todo' -- todo: index\n"),
        vec![(0, "todo: index".to_string())]
    );
    assert_eq!(
        found("style.css", "a { color: red; } /* TODO theme */\n"),
        vec![(0, "TODO theme".to_string())]
    );
    assert_eq!(
        found("Dockerfile", "# TODO: slimmer image\n"),
        vec![(0, "TODO: slimmer image".to_string())]
    );
    assert!(syntax(Path::new("notes.txt")).is_none());
    assert!(syntax(Path::new("data.json")).is_none());
}

#[test]
fn an_unclosed_string_ends_with_its_line() {
    assert_eq!(
        found(
            "a.java",
            "char c = '\"'; // TODO: escape\n\"open\n// TODO next\n"
        ),
        vec![
            (0, "TODO: escape".to_string()),
            (2, "TODO next".to_string())
        ]
    );
}

#[test]
fn the_scan_skips_dependencies_and_unknown_files() {
    let root = Path::new("/p");
    assert!(scanned(root, Path::new("/p/src/main.rs")));
    assert!(!scanned(root, Path::new("/p/node_modules/x/index.js")));
    assert!(!scanned(root, Path::new("/p/target/debug/build.rs")));
    assert!(!scanned(root, Path::new("/p/.git/hooks/pre-commit.sh")));
    assert!(!scanned(root, Path::new("/p/README.txt")));
    assert!(!scanned(root, Path::new("/elsewhere/main.rs")));
}

#[test]
fn the_project_scan_reads_the_files_on_disk() {
    let root = std::env::temp_dir().join(format!("atelier-todo-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join("node_modules/dep")).unwrap();
    std::fs::write(
        root.join("src/a.rs"),
        "// TODO one\nfn a() {}\n// FIXME two\n",
    )
    .unwrap();
    std::fs::write(root.join("src/b.rs"), "fn b() { todo!() }\n").unwrap();
    std::fs::write(root.join("node_modules/dep/i.js"), "// TODO dep\n").unwrap();
    let mut files = Vec::new();
    scan_project_matching(
        &root,
        &compile(&defaults()),
        &AtomicBool::new(false),
        |path, todos| files.push((path, todos.len())),
    );
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(files, vec![(root.join("src").join("a.rs"), 2)]);
}

#[test]
fn the_patterns_of_the_user_replace_todo_and_fixme() {
    let syntax = syntax(Path::new("a.rs")).unwrap();
    let text = "// TODO: no\n// HACK: around it\n// hack: lower\n// @bug here\n";
    let patterns = [
        Pattern::new(r"\bHACK\b.*", true),
        Pattern::new(r"@bug\b.*", false),
    ];
    let todos = todos_matching(text, syntax, &compile(&patterns));
    let shown: Vec<(usize, usize, &str)> = todos
        .iter()
        .map(|t| (t.line, t.length, t.text.as_str()))
        .collect();
    assert_eq!(shown, vec![(1, 4, "HACK: around it"), (3, 4, "@bug here")]);
}

#[test]
fn no_pattern_finds_nothing() {
    let syntax = syntax(Path::new("a.rs")).unwrap();
    assert!(todos_matching("// TODO x\n", syntax, &compile(&[])).is_empty());
    let invalid = [Pattern::new("todo(", false), Pattern::new("  ", false)];
    assert!(todos_matching("// TODO x\n", syntax, &compile(&invalid)).is_empty());
}
