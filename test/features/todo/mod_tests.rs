use super::*;

fn todo(line: usize) -> Todo {
    Todo {
        line,
        column: 3,
        length: 4,
        text: format!("TODO {line}"),
        fixme: false,
    }
}

fn found() -> Found {
    let mut found = Found::default();
    found.scanned(PathBuf::from("b.rs"), vec![todo(1)]);
    found.scanned(PathBuf::from("a.rs"), vec![todo(2), todo(7)]);
    found
}

#[test]
fn the_tree_lists_the_files_by_path_with_their_todos() {
    let found = found();
    assert_eq!(found.counts(), (3, 2));
    let rows: Vec<String> = found
        .rows(&HashSet::new())
        .iter()
        .map(|row| match row {
            Row::File(path, n) => format!("{} {n}", path.display()),
            Row::Item(_, todo) => format!("  {}", todo.line),
        })
        .collect();
    assert_eq!(rows, ["a.rs 2", "  2", "  7", "b.rs 1", "  1"]);
    let collapsed = HashSet::from([PathBuf::from("a.rs")]);
    assert_eq!(found.rows(&collapsed).len(), 3, "a.rs keeps only its row");
}

#[test]
fn a_saved_file_replaces_what_the_scan_found() {
    let mut found = found();
    found.update_file(PathBuf::from("a.rs"), Vec::new());
    assert_eq!(found.counts(), (1, 1), "a file without TODOs is not listed");
    assert_eq!(found.rows(&HashSet::new()).len(), 2);
    // The scan reaching a file after its save keeps the saved version.
    found.scanned(PathBuf::from("a.rs"), vec![todo(4)]);
    assert_eq!(found.counts(), (1, 1));
    found.update_file(PathBuf::from("c.rs"), vec![todo(0)]);
    assert_eq!(found.counts(), (2, 2));
}
