use super::*;
use crate::plugins::builtins::git::repo::tests::TempRepo;

fn changes(t: &TempRepo) -> Vec<Change> {
    t.repo.status().unwrap().1
}

#[test]
fn shelved_changes_leave_the_working_copy_and_come_back() {
    let t = TempRepo::new("shelf");
    t.write("a.txt", "1\n2\n3\n");
    t.write("gone.txt", "g\n");
    t.write("old.txt", "o\n");
    t.write("other.txt", "x\n");
    t.commit_all("init");
    t.write("a.txt", "1\ntwo\n3\n");
    std::fs::remove_file(t.repo.abs("gone.txt")).unwrap();
    t.write("new.txt", "n\n");
    t.repo.run(&["add", "new.txt"]).unwrap();
    t.repo.run(&["mv", "old.txt", "renamed.txt"]).unwrap();
    t.write("other.txt", "X\n");
    let shelf = t.path.join(".atelier").join("shelf");
    let shelved: Vec<Change> = changes(&t)
        .into_iter()
        .filter(|c| c.path != "other.txt")
        .collect();
    assert_eq!(shelved.len(), 4);
    let dir = shelve(&t.repo, &shelf, "work", &shelved).unwrap();
    assert!(dir.join(PATCH).is_file());
    // Only other.txt is still changed (and the shelf itself, not under Git yet here).
    let left: Vec<String> = changes(&t)
        .into_iter()
        .filter(|c| !c.path.starts_with(".atelier"))
        .map(|c| c.path)
        .collect();
    assert_eq!(left, ["other.txt"]);
    assert_eq!(
        std::fs::read_to_string(t.repo.abs("a.txt")).unwrap(),
        "1\n2\n3\n"
    );
    assert!(t.repo.abs("gone.txt").exists());
    assert!(!t.repo.abs("new.txt").exists());
    assert!(t.repo.abs("old.txt").exists() && !t.repo.abs("renamed.txt").exists());
    let entries = list(&shelf);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].info.name, "work");
    assert_eq!(entries[0].info.files.len(), 4);
    unshelve(&t.repo, &entries[0]).unwrap();
    assert!(
        list(&shelf).is_empty(),
        "applied, the changes leave the shelf"
    );
    assert_eq!(
        std::fs::read_to_string(t.repo.abs("a.txt")).unwrap(),
        "1\ntwo\n3\n"
    );
    assert!(!t.repo.abs("gone.txt").exists());
    assert_eq!(
        std::fs::read_to_string(t.repo.abs("new.txt")).unwrap(),
        "n\n"
    );
    assert!(t.repo.abs("renamed.txt").exists() && !t.repo.abs("old.txt").exists());
    let back: Vec<(String, Kind)> = changes(&t)
        .into_iter()
        .filter(|c| !c.path.starts_with(".atelier"))
        .map(|c| (c.path, c.kind))
        .collect();
    assert!(back.contains(&("a.txt".into(), Kind::Modified)));
    assert!(back.contains(&("new.txt".into(), Kind::Added)));
    assert!(back.contains(&("gone.txt".into(), Kind::Deleted)));
}

#[test]
fn a_conflict_on_unshelve_is_reported_and_the_changes_stay_shelved() {
    let t = TempRepo::new("shelf-conflict");
    t.write("a.txt", "1\n2\n3\n");
    t.commit_all("init");
    t.write("a.txt", "1\ntwo\n3\n");
    let shelf = t.path.join(".atelier").join("shelf");
    shelve(&t.repo, &shelf, "", &changes(&t)).unwrap();
    // The same line changed and committed meanwhile.
    t.write("a.txt", "1\nTWO\n3\n");
    t.commit_all("other");
    let entries = list(&shelf);
    assert!(unshelve(&t.repo, &entries[0]).is_err());
    assert_eq!(list(&shelf).len(), 1, "kept on the shelf");
    let text = std::fs::read_to_string(t.repo.abs("a.txt")).unwrap();
    assert!(text.contains("<<<<<<<") && text.contains("two") && text.contains("TWO"));
    let conflicted = changes(&t)
        .into_iter()
        .any(|c| c.path == "a.txt" && c.kind == Kind::Conflicted);
    assert!(conflicted);
}

#[test]
fn nothing_to_shelve_leaves_no_folder() {
    let t = TempRepo::new("shelf-empty");
    t.write("a.txt", "a\n");
    t.commit_all("init");
    t.write("u.txt", "untracked\n");
    let shelf = t.path.join(".atelier").join("shelf");
    assert!(shelve(&t.repo, &shelf, "x", &changes(&t)).is_err());
    assert!(list(&shelf).is_empty());
}
