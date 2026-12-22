use super::*;

#[test]
fn toggling_sets_and_removes() {
    let mut list = Vec::new();
    let path = Path::new("/p/a.rs");
    assert!(toggle(&mut list, path, 3, "  let x = 1;  "));
    assert_eq!(list[0].text, "let x = 1;");
    assert!(!toggle(&mut list, path, 3, "let x = 1;"));
    assert!(list.is_empty());
}

#[test]
fn a_bookmark_follows_its_line() {
    let path = Path::new("/p/a.rs");
    let mut list = vec![Bookmark {
        path: path.to_path_buf(),
        line: 1,
        text: "fn b() {}".into(),
        number: None,
        description: String::new(),
    }];
    // Two lines were added above it.
    let lines = ["// new", "// new", "fn a() {}", "fn b() {}"];
    assert!(follow(&mut list, path, &lines));
    assert_eq!(list[0].line, 3);
    // Nothing changes when the line is still there.
    assert!(!follow(&mut list, path, &lines));
    // Another file's bookmarks are left alone.
    assert!(!follow(&mut list, Path::new("/p/b.rs"), &["x"]));
}

#[test]
fn a_number_belongs_to_one_bookmark() {
    let mut list = Vec::new();
    let (a, b) = (Path::new("/p/a.rs"), Path::new("/p/b.rs"));
    assert!(number(&mut list, a, 1, "one", 3));
    // The same number on another line moves it there.
    assert!(number(&mut list, b, 5, "five", 3));
    assert_eq!(list.iter().filter(|x| x.number == Some(3)).count(), 1);
    assert_eq!(list.iter().find(|x| x.number == Some(3)).unwrap().path, b);
    // A plain bookmark takes the number.
    assert!(toggle(&mut list, a, 9, "nine"));
    assert!(number(&mut list, a, 9, "nine", 1));
    assert_eq!(list.len(), 3);
    // Again on the same line takes it off, and the bookmark stays.
    assert!(!number(&mut list, a, 9, "nine", 1));
    assert_eq!(list.len(), 3);
}

#[test]
fn a_description_is_given_with_a_number_or_none() {
    let mut list = Vec::new();
    let (a, b) = (Path::new("/p/a.rs"), Path::new("/p/b.rs"));
    // A line without a bookmark gets one.
    describe(&mut list, a, 2, " two ", "  the parser  ", Some(4));
    assert_eq!(list.len(), 1);
    assert_eq!(
        (
            list[0].text.as_str(),
            list[0].description.as_str(),
            list[0].number
        ),
        ("two", "the parser", Some(4))
    );
    // Its number goes to another line described with it.
    describe(&mut list, b, 7, "seven", "", Some(4));
    assert_eq!(list[0].number, None);
    assert_eq!(list[1].number, Some(4));
    // Described again: the same bookmark, without a number now.
    describe(&mut list, b, 7, "seven", "lexer", None);
    assert_eq!(list.len(), 2);
    assert_eq!(
        (list[1].description.as_str(), list[1].number),
        ("lexer", None)
    );
}

#[test]
fn the_description_is_saved_with_the_bookmark_and_read_back() {
    let base = std::env::temp_dir().join(format!("atelier-bookmarks-{}", std::process::id()));
    let root = Path::new("/p");
    let mut list = Vec::new();
    describe(&mut list, Path::new("/p/a.rs"), 1, "one", "why", None);
    toggle(&mut list, Path::new("/p/a.rs"), 5, "five");
    save(&base, root, &list);
    let read = load(&base, root);
    let _ = std::fs::remove_dir_all(&base);
    assert_eq!(read, list);
    // A bookmark saved before descriptions existed reads with none.
    let old: Vec<Bookmark> =
        serde_json::from_str(r#"[{"path": "/p/a.rs", "line": 0, "text": "x"}]"#).unwrap();
    assert_eq!(old[0].description, "");
    assert!(!serde_json::to_string(&old).unwrap().contains("description"));
}
