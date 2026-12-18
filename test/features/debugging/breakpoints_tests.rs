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
    assert_eq!(all.all().get(path), Some(&vec![3, 7]));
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
