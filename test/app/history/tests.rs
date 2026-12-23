use super::*;

fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-history-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_version_is_kept_once_and_the_latest_comes_first() {
    let base = temp("keep");
    let (root, file) = (Path::new("/p"), Path::new("/p/a.rs"));
    record(&base, root, file, "one\n");
    record(&base, root, file, "one\n");
    record(&base, root, file, "one\ntwo\n");
    let versions = list(&base, root, file);
    assert_eq!(versions.len(), 2);
    assert_eq!(fs::read_to_string(&versions[0].path).unwrap(), "one\ntwo\n");
    assert_eq!(fs::read_to_string(&versions[1].path).unwrap(), "one\n");
    // Another file has its own versions.
    assert!(list(&base, root, Path::new("/p/b.rs")).is_empty());
    let _ = fs::remove_dir_all(base);
}

#[test]
fn the_oldest_versions_go_first() {
    let base = temp("prune");
    let (root, file) = (Path::new("/p"), Path::new("/p/a.rs"));
    for i in 0..(MAX_VERSIONS + 5) {
        record(&base, root, file, &format!("version {i}\n"));
    }
    let versions = list(&base, root, file);
    assert_eq!(versions.len(), MAX_VERSIONS);
    assert_eq!(
        fs::read_to_string(&versions[0].path).unwrap(),
        format!("version {}\n", MAX_VERSIONS + 4)
    );
    let _ = fs::remove_dir_all(base);
}

#[test]
fn changes_count_the_lines() {
    assert_eq!(changes("a\nb\nc\n", "a\nx\nc\nd\n"), (2, 1));
}

#[test]
fn a_comparison_keeps_the_changes_and_a_few_lines_around() {
    let old: String = (1..=20).map(|i| format!("line {i}\n")).collect();
    let new = old.replace("line 10\n", "ten\n");
    let rows = compare(&old, &new);
    assert!(rows.contains(&Row::Removed(10, "line 10".into())));
    assert!(rows.contains(&Row::Added(10, "ten".into())));
    assert!(rows.contains(&Row::Same(7, "line 7".into())));
    assert!(!rows.iter().any(|r| matches!(r, Row::Same(6, _))));
    assert!(compare(&old, &old).is_empty());
}

#[test]
fn the_history_of_a_folder_lists_the_versions_of_its_files() {
    let base = temp("folder");
    let root = base.join("project");
    let (a, b, c) = (
        root.join("src/a.rs"),
        root.join("src/b.rs"),
        root.join("c.rs"),
    );
    fs::create_dir_all(root.join("src")).unwrap();
    fs::write(&a, "a2\n").unwrap();
    fs::write(&c, "c\n").unwrap();
    // A moment between two files, for their order.
    let pause = || std::thread::sleep(std::time::Duration::from_millis(3));
    record(&base, &root, &a, "a1\n");
    record(&base, &root, &a, "a2\n");
    pause();
    // b.rs is no longer on disk.
    record(&base, &root, &b, "b\n");
    pause();
    record(&base, &root, &c, "c\n");
    let under = changes_under(&base, &root, &root.join("src"));
    assert_eq!(under.len(), 3);
    assert!(under.iter().all(|c| c.file.starts_with(root.join("src"))));
    let kinds: Vec<(String, Kind)> = under
        .iter()
        .map(|c| (relative(&root, &c.file), c.kind))
        .collect();
    assert_eq!(
        kinds,
        [
            ("src/b.rs".to_string(), Kind::Deleted),
            ("src/a.rs".to_string(), Kind::Changed),
            ("src/a.rs".to_string(), Kind::Created),
        ]
    );
    // The change of a.rs knows the version before it.
    assert_eq!(
        fs::read_to_string(under[1].previous.as_ref().unwrap()).unwrap(),
        "a1\n"
    );
    assert!(under[2].previous.is_none());
    assert_eq!(changes_under(&base, &root, &root).len(), 4);
    let _ = fs::remove_dir_all(base);
}

#[test]
fn folders_of_versions_without_their_path_are_left_out() {
    let base = temp("old-layout");
    let root = base.join("project");
    let file = root.join("a.rs");
    record(&base, &root, &file, "one\n");
    let folder = folder(&base, &root, &file);
    fs::remove_file(folder.join(PATH_FILE)).unwrap();
    // The versions of the file are still there, but not in the history of the project.
    assert_eq!(list(&base, &root, &file).len(), 1);
    assert!(changes_under(&base, &root, &root).is_empty());
    // A new version names the folder again.
    record(&base, &root, &file, "two\n");
    assert_eq!(changes_under(&base, &root, &root).len(), 2);
    let _ = fs::remove_dir_all(base);
}

#[test]
fn labels_are_kept_the_latest_first() {
    let base = temp("labels");
    let root = Path::new("/p");
    assert!(labels(&base, root).is_empty());
    put_label(&base, root, "  first\n");
    put_label(&base, root, "second");
    put_label(&base, root, "   ");
    let all = labels(&base, root);
    let names: Vec<&str> = all.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["second", "first"]);
    assert!(all[0].at > all[1].at);
    // Another project has its own.
    assert!(labels(&base, Path::new("/q")).is_empty());
    let _ = fs::remove_dir_all(base);
}

fn change(file: &str, at: u64) -> Change {
    Change {
        file: PathBuf::from(file),
        version: Version {
            path: PathBuf::from(format!("{at}.txt")),
            at,
            size: 0,
        },
        previous: None,
        kind: Kind::Changed,
    }
}

#[test]
fn a_timeline_puts_the_labels_among_the_changes_and_filters_them() {
    let root = Path::new("/p");
    let changes = [change("/p/src/a.rs", 30), change("/p/b.rs", 10)];
    let labels = [Label {
        at: 20,
        name: "Before Update".into(),
    }];
    let at = |entries: Vec<Entry>| entries.iter().map(Entry::at).collect::<Vec<_>>();
    assert_eq!(at(timeline(&changes, &labels, root, "")), [30, 20, 10]);
    assert_eq!(at(timeline(&changes, &labels, root, "SRC/")), [30]);
    assert_eq!(at(timeline(&changes, &labels, root, "update")), [20]);
    // At the same time, the change comes above the label.
    let same = [Label {
        at: 30,
        name: "x".into(),
    }];
    assert!(matches!(
        timeline(&changes, &same, root, "")[0],
        Entry::Change(_)
    ));
}

#[test]
fn a_deleted_file_is_restored_and_a_changed_one_keeps_its_text_first() {
    let base = temp("restore");
    let root = base.join("project");
    let file = root.join("deep/a.rs");
    record(&base, &root, &file, "old\n");
    let old = list(&base, &root, &file)[0].path.clone();
    restore(&base, &root, &old, &file).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "old\n");
    fs::write(&file, "new\n").unwrap();
    restore(&base, &root, &old, &file).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "old\n");
    let texts: Vec<String> = list(&base, &root, &file)
        .iter()
        .map(|v| fs::read_to_string(&v.path).unwrap())
        .collect();
    assert_eq!(texts, ["old\n", "new\n", "old\n"]);
    let _ = fs::remove_dir_all(base);
}
