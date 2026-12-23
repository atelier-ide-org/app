use super::*;
use crate::plugins::builtins::git::repo::tests::TempRepo;

fn set(paths: &[&str]) -> BTreeSet<String> {
    paths.iter().map(|p| p.to_string()).collect()
}

fn lists() -> ChangeLists {
    let mut lists = ChangeLists::default();
    lists.create("feature").unwrap();
    lists
}

#[test]
fn new_changes_go_to_the_active_list_and_stay_in_theirs() {
    let mut lists = lists();
    let default = lists.active.clone();
    assert!(lists.sync(&set(&["a.rs", "b.rs"])));
    assert_eq!(lists.list_of("a.rs"), default);
    lists.move_files(&["b.rs".into()], "feature");
    lists.set_active("feature");
    assert!(lists.sync(&set(&["a.rs", "b.rs", "c.rs"])));
    assert_eq!(lists.list_of("a.rs"), default, "a change keeps its list");
    assert_eq!(lists.list_of("b.rs"), "feature");
    assert_eq!(
        lists.list_of("c.rs"),
        "feature",
        "a new one goes to the active list"
    );
    // Committed or rolled back: no longer in a list.
    assert!(lists.sync(&set(&["c.rs"])));
    assert!(lists.lists.iter().all(|l| !l.files.contains("a.rs")));
    assert!(!lists.sync(&set(&["c.rs"])), "nothing changed");
}

#[test]
fn files_expected_go_to_their_list_when_they_change() {
    let mut lists = lists();
    lists.expect(&["a.rs".into()], "feature");
    lists.sync(&set(&["a.rs", "b.rs"]));
    assert_eq!(lists.list_of("a.rs"), "feature");
    assert_eq!(lists.list_of("b.rs"), lists.active);
}

#[test]
fn names_are_unique_and_not_empty() {
    let mut lists = lists();
    assert!(lists.create("  ").is_err());
    assert!(lists.create("feature").is_err());
    assert_eq!(lists.create(" fix ").unwrap(), "fix");
    assert!(lists.rename("fix", "feature").is_err());
    let active = lists.active.clone();
    assert_eq!(lists.rename(&active, "main work").unwrap(), "main work");
    assert_eq!(
        lists.active, "main work",
        "the active list keeps being active"
    );
}

#[test]
fn a_list_deleted_gives_its_files_to_the_active_one() {
    let mut lists = lists();
    lists.sync(&set(&["a.rs"]));
    lists.move_files(&["a.rs".into()], "feature");
    let active = lists.active.clone();
    assert!(lists.remove(&active).is_empty(), "the active list stays");
    assert_eq!(lists.remove("feature"), ["a.rs"]);
    assert!(!lists.exists("feature"));
    assert_eq!(lists.list_of("a.rs"), active);
    assert!(lists.lists[0].files.contains("a.rs"));
}

#[test]
fn lists_are_kept_in_the_project_out_of_version_control() {
    let root = std::env::temp_dir().join(format!("atelier-changelists-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut lists = lists();
    lists.sync(&set(&["a.rs", "b.rs"]));
    lists.move_files(&["b.rs".into()], "feature");
    lists.set_active("feature");
    lists.save(&root);
    let read = ChangeLists::load(&root);
    assert_eq!(read, lists);
    let ignored = std::fs::read_to_string(root.join(".atelier/.gitignore")).unwrap();
    assert!(ignored.lines().any(|l| l == "changelists.json"));
    // A file edited by hand: repaired.
    std::fs::write(
        root.join(".atelier/changelists.json"),
        r#"{"lists": [{"name": "x", "files": ["a"]}, {"name": "x"}, {"name": "y", "files": ["a"]}], "active": "z"}"#,
    )
    .unwrap();
    let read = ChangeLists::load(&root);
    let names: Vec<&str> = read.lists.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["x", "y"]);
    assert_eq!(read.active, "x");
    assert!(read.lists[1].files.is_empty(), "a file in one list only");
    let _ = std::fs::remove_dir_all(&root);
}

fn plugin(t: &TempRepo, lists: ChangeLists) -> GitPlugin {
    let mut plugin = GitPlugin {
        repo: Some(t.repo.clone()),
        changelists: lists,
        ..Default::default()
    };
    plugin.apply(load(&t.repo).unwrap());
    plugin
}

#[test]
fn only_the_active_list_is_checked_for_the_commit() {
    let t = TempRepo::new("changelists");
    t.write("a.txt", "a\n");
    t.write("b.txt", "b\n");
    t.commit_all("init");
    t.write("a.txt", "A\n");
    t.write("b.txt", "B\n");
    let mut lists = lists();
    lists.sync(&set(&["b.txt"]));
    lists.move_files(&["b.txt".into()], "feature");
    let mut plugin = plugin(&t, lists);
    let checked: Vec<String> = plugin.checked().into_iter().map(|c| c.path).collect();
    assert_eq!(checked, ["a.txt"], "b.txt is in another list");
    plugin.move_to_list(vec!["a.txt".into()], "feature");
    assert!(plugin.checked().is_empty());
    plugin.activate_list("feature");
    let checked: Vec<String> = plugin.checked().into_iter().map(|c| c.path).collect();
    assert_eq!(checked, ["a.txt", "b.txt"]);
}
