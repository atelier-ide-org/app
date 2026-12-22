use super::*;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-break-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

#[test]
fn toggling_sets_and_removes() {
    let mut all = Breakpoints::default();
    let path = Path::new("/p/a.rs");
    assert!(all.toggle(path, 7));
    assert!(all.toggle(path, 3));
    assert_eq!(all.lines(path), [3, 7]);
    assert_eq!(
        all.all().get(path),
        Some(&vec![Breakpoint::at(3), Breakpoint::at(7)])
    );
    assert!(!all.toggle(path, 7));
    assert_eq!(all.lines(path), [3]);
    assert!(!all.toggle(path, 3));
    // No file is left without a line.
    assert!(all.all().is_empty());
    assert!(all.lines(Path::new("/p/b.rs")).is_empty());
}

#[test]
fn a_breakpoint_follows_its_line() {
    let mut all = Breakpoints::default();
    let path = Path::new("/p/a.rs");
    all.toggle(path, 1);
    // The text of its line is read the first time the document is seen.
    assert!(!all.follow(path, "fn a() {}\nfn b() {}\n"));
    // Two lines were added above it.
    let longer = "// new\n// new\nfn a() {}\nfn b() {}\n";
    assert!(all.follow(path, longer));
    assert_eq!(all.lines(path), [3]);
    // Nothing moves while the text is the same.
    assert!(!all.follow(path, longer));
    // A line removed above takes it back up.
    assert!(all.follow(path, "// new\nfn a() {}\nfn b() {}\n"));
    assert_eq!(all.lines(path), [2]);
    // The breakpoints of another file are left alone.
    assert!(!all.follow(Path::new("/p/b.rs"), "x"));
}

#[test]
fn a_line_written_again_keeps_its_breakpoint() {
    let mut all = Breakpoints::default();
    let path = Path::new("/p/a.rs");
    all.toggle(path, 1);
    all.follow(path, "a\nlet x = 1;\nc\n");
    assert!(!all.follow(path, "a\nlet x = 2;\nc\n"));
    assert_eq!(all.lines(path), [1]);
    // It follows the text the line has now.
    assert!(all.follow(path, "new\na\nlet x = 2;\nc\n"));
    assert_eq!(all.lines(path), [2]);
}

#[test]
fn breakpoints_that_meet_become_one() {
    let mut all = Breakpoints::default();
    let path = Path::new("/p/a.rs");
    all.toggle(path, 0);
    all.toggle(path, 2);
    all.follow(path, "same\nother\nsame\n");
    // One of the two lines went: both find their text on the one that is left.
    assert!(all.follow(path, "other\nsame\n"));
    assert_eq!(all.lines(path), [1]);
    assert!(!all.toggle(path, 1));
    assert!(all.all().is_empty());
}

#[test]
fn breakpoints_are_kept_for_their_project() {
    let base = folder("kept");
    let root = Path::new("/p");
    let path = Path::new("/p/src/a.rs");
    let mut all = Breakpoints::load(&base, root);
    assert!(all.all().is_empty());
    all.toggle(path, 4);
    all.toggle(path, 1);
    all.toggle(Path::new("/p/b.rs"), 0);
    all.follow(path, "0\none\n2\n3\nfour\n");

    let mut again = Breakpoints::load(&base, root);
    assert_eq!(again.lines(path), [1, 4]);
    assert_eq!(again.lines(Path::new("/p/b.rs")), [0]);
    // They still know their lines: they follow them in the text as it is now.
    assert!(again.follow(path, "new\n0\none\n2\n3\nfour\n"));
    assert_eq!(again.lines(path), [2, 5]);
    // Another project has its own.
    assert!(Breakpoints::load(&base, Path::new("/q")).all().is_empty());

    again.toggle(path, 2);
    again.toggle(path, 5);
    again.toggle(Path::new("/p/b.rs"), 0);
    assert!(Breakpoints::load(&base, root).all().is_empty());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn the_settings_of_a_breakpoint_are_kept_and_follow_its_line() {
    let base = folder("settings");
    let root = Path::new("/p");
    let path = Path::new("/p/a.rs");
    let mut all = Breakpoints::load(&base, root);
    let conditional = Breakpoint {
        line: 1,
        condition: Some("x > 2".into()),
        ..Breakpoint::default()
    };
    // Set by its settings when the line had none.
    assert!(all.update(path, conditional.clone()));
    assert!(!all.update(path, conditional.clone()));
    assert_eq!(all.at(path, 1), Some(&conditional));
    all.follow(path, "a\nlet x = 1;\n");
    assert!(all.follow(path, "new\na\nlet x = 1;\n"));
    assert_eq!(all.at(path, 2), Some(&conditional.moved(2)));

    let again = Breakpoints::load(&base, root);
    assert_eq!(again.get(path), [conditional.moved(2)]);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn breakpoints_saved_before_their_settings_are_read() {
    let base = folder("old");
    let root = Path::new("/p");
    let file = file_of(&base, "breakpoints", root);
    fs::create_dir_all(file.parent().expect("folder")).expect("folder");
    fs::write(&file, r#"[{"path": "/p/a.rs", "line": 3, "text": "x"}]"#).expect("file");
    assert_eq!(
        Breakpoints::load(&base, root).get(Path::new("/p/a.rs")),
        [Breakpoint::at(3)]
    );
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_breakpoint_turned_off_is_kept_and_not_told() {
    let base = folder("enabled");
    let root = Path::new("/p");
    let path = Path::new("/p/a.rs");
    let mut all = Breakpoints::load(&base, root);
    all.toggle(path, 2);
    all.toggle(path, 5);
    assert!(all.set_enabled(path, 2, false));
    // Already off; and no breakpoint on that line.
    assert!(!all.set_enabled(path, 2, false));
    assert!(!all.set_enabled(path, 3, true));
    assert!(all.at(path, 2).is_some_and(|b| b.disabled));
    // Only the one that is on is told to the adapter.
    assert_eq!(all.enabled(path), [Breakpoint::at(5)]);
    assert_eq!(all.all_enabled().get(path), Some(&vec![Breakpoint::at(5)]));
    // Kept off with the project.
    let again = Breakpoints::load(&base, root);
    assert!(again.at(path, 2).is_some_and(|b| b.disabled));
    assert!(again.at(path, 5).is_some_and(|b| !b.disabled));
    // A file whose breakpoints are all off has none to tell.
    let mut again = again;
    again.set_enabled(path, 5, false);
    assert!(again.all_enabled().is_empty());
    assert!(again.set_enabled(path, 2, true));
    assert_eq!(again.enabled(path), [Breakpoint::at(2)]);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn a_breakpoint_that_is_on_is_written_as_before() {
    let text = serde_json::to_string(&Breakpoint::at(1)).unwrap();
    assert!(!text.contains("disabled"));
    let off: Breakpoint = serde_json::from_str(r#"{"line": 1, "disabled": true}"#).unwrap();
    assert!(off.disabled);
}
