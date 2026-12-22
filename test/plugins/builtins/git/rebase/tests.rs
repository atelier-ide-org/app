use super::*;
use crate::plugins::builtins::git::{
    diff,
    repo::{State, tests::TempRepo},
};

fn entry(hash: &str, action: Action, edited: &str) -> Entry {
    Entry {
        action,
        edited: edited.into(),
        ..Entry::new(hash, &format!("subject {hash}"), &format!("message {hash}"))
    }
}

#[test]
fn the_todo_picks_rewords_squashes_and_drops() {
    let entries = [
        entry("a1", Action::Reword, "better a1\n\nbody"),
        entry("b2", Action::Squash, "a1 and b2"),
        entry("c3", Action::Drop, ""),
        entry("d4", Action::Fixup, ""),
        entry("e5", Action::Pick, ""),
        entry("f6", Action::Reword, "message f6"),
    ];
    let (todo, messages) = plan(&entries);
    let amend = |n: usize| {
        format!(
            "exec git commit --amend --allow-empty --no-verify --cleanup=whitespace -F \
             \"$(git rev-parse --git-path atelier-rebase/msg-{n})\""
        )
    };
    let expected = [
        "pick a1 subject a1".to_string(),
        amend(0),
        "squash b2 subject b2".into(),
        "drop c3 subject c3".into(),
        // The squash group ends after the fixup that follows the dropped commit.
        "fixup d4 subject d4".into(),
        amend(1),
        "pick e5 subject e5".into(),
        // A reword that keeps the message is a pick.
        "pick f6 subject f6".into(),
    ];
    assert_eq!(todo, expected.join("\n") + "\n");
    assert_eq!(
        messages,
        [
            ("msg-0".to_string(), "better a1\n\nbody\n".to_string()),
            ("msg-1".to_string(), "a1 and b2\n".to_string()),
        ]
    );
}

#[test]
fn a_list_that_cannot_run_says_why() {
    let squash_first = [entry("a", Action::Drop, ""), entry("b", Action::Fixup, "")];
    assert_eq!(check(&squash_first), Some("git.rebase_squash_first"));
    let empty = [entry("a", Action::Reword, "  ")];
    assert_eq!(check(&empty), Some("git.rebase_empty_message"));
    let fine = [entry("a", Action::Pick, ""), entry("b", Action::Squash, "")];
    assert_eq!(check(&fine), None);
}

#[test]
fn merges_are_left_out_of_the_commits() {
    let out = "h1\x1fp0\x1fFirst\x1fFirst\n\nbody\n\x1e\nh2\x1fh1 x9\x1fMerge\x1fMerge\n\x1e\nh3\x1fh2\x1fThird\x1fThird\n\x1e\n";
    let (entries, merges) = parse_commits(out);
    assert!(merges);
    let hashes: Vec<&str> = entries.iter().map(|e| e.hash.as_str()).collect();
    assert_eq!(hashes, ["h1", "h3"]);
    assert_eq!(entries[0].message, "First\n\nbody");
    assert_eq!(entries[0].action, Action::Pick);
}

fn log(t: &TempRepo) -> Vec<String> {
    t.repo
        .read(&["log", "--reverse", "--format=%B%x1e"])
        .unwrap()
        .split('\x1e')
        .map(|m| m.trim().to_string())
        .filter(|m| !m.is_empty())
        .collect()
}

#[test]
fn rebases_a_branch_without_an_editor() {
    let t = TempRepo::new("rebase-interactive");
    t.write("base.txt", "base\n");
    t.commit_all("base");
    for name in ["a", "b", "c", "d"] {
        t.write(&format!("{name}.txt"), &format!("{name}\n"));
        t.commit_all(&format!("add {name}"));
    }
    let from = t.repo.read(&["rev-parse", "HEAD~3"]).unwrap();
    let (mut entries, merges) = commits(&t.repo, from.trim(), false).unwrap();
    assert!(!merges);
    let subjects: Vec<&str> = entries.iter().map(|e| e.subject.as_str()).collect();
    assert_eq!(subjects, ["add a", "add b", "add c", "add d"]);
    // d first and reworded, b squashed into a with a message of its own, c dropped.
    let d = entries.remove(3);
    entries.insert(0, d);
    entries[0].action = Action::Reword;
    entries[0].edited = "add d first\n\nwith a body".into();
    entries[2].action = Action::Squash;
    entries[2].edited = "add a and b".into();
    entries[3].action = Action::Drop;
    run(&t.repo, Some(&format!("{}^", from.trim())), &entries).unwrap();
    assert_eq!(t.repo.state(), State::Clean);
    assert_eq!(
        log(&t),
        ["base", "add d first\n\nwith a body", "add a and b"]
    );
    assert!(!t.repo.abs("c.txt").exists());
    assert!(t.repo.abs("b.txt").exists());
}

#[test]
fn a_conflict_stops_the_rebase_until_it_is_continued() {
    let t = TempRepo::new("rebase-conflict");
    t.write("f.txt", "one\n");
    t.commit_all("one");
    t.write("f.txt", "two\n");
    t.commit_all("two");
    t.write("f.txt", "three\n");
    t.commit_all("three");
    let from = t.repo.read(&["rev-parse", "HEAD~1"]).unwrap();
    let (mut entries, _) = commits(&t.repo, from.trim(), false).unwrap();
    // "three" before "two": it no longer applies.
    entries.swap(0, 1);
    entries[0].action = Action::Reword;
    entries[0].edited = "three, reworded".into();
    assert!(run(&t.repo, Some(&format!("{}^", from.trim())), &entries).is_err());
    assert_eq!(t.repo.state(), State::Rebasing);
    // At the first of its two commits; the amend of its message is not one.
    assert_eq!(progress(t.repo.git_dir()), Some((1, 2)));
    t.write("f.txt", "three\n");
    t.repo.run(&["add", "f.txt"]).unwrap();
    // Continued without the variables of the IDE: the message still comes from its file.
    let _ = t.repo.run(&["rebase", "--continue"]);
    if t.repo.state() == State::Rebasing {
        t.write("f.txt", "two\n");
        t.repo.run(&["add", "f.txt"]).unwrap();
        t.repo.run(&["rebase", "--continue"]).unwrap();
    }
    assert_eq!(t.repo.state(), State::Clean);
    assert_eq!(log(&t), ["one", "three, reworded", "two"]);
}

#[test]
fn a_patch_of_some_changes_applies_to_the_working_tree() {
    let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n";
    let new = "1\nTWO\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\nsixteen\n";
    let hunks = diff::hunks(old, new);
    assert_eq!(hunks.len(), 2);
    let patch_text = patch("f.txt", old, &hunks, &[false, true]);
    assert!(patch_text.starts_with("diff --git a/f.txt b/f.txt\n--- a/f.txt\n+++ b/f.txt\n"));
    assert!(patch_text.contains("@@ -13,3 +13,4 @@\n 13\n 14\n 15\n+sixteen\n"));
    assert_eq!(patch("f.txt", old, &hunks, &[false, false]), "");

    let t = TempRepo::new("pick-changes");
    t.write("f.txt", old);
    t.commit_all("old");
    apply(&t.repo, &patch_text).unwrap();
    let text = std::fs::read_to_string(t.repo.abs("f.txt")).unwrap();
    assert_eq!(text, format!("{old}sixteen\n"));
    // Both changes, close enough to be one hunk of the patch.
    let near_old = "a\nb\nc\nd\n";
    let near_new = "A\nb\nc\nD\n";
    let near = diff::hunks(near_old, near_new);
    let both = patch("g.txt", near_old, &near, &[true, true]);
    assert_eq!(both.matches("@@ ").count(), 1);
    t.write("g.txt", near_old);
    t.commit_all("near");
    apply(&t.repo, &both).unwrap();
    assert_eq!(
        std::fs::read_to_string(t.repo.abs("g.txt")).unwrap(),
        near_new
    );
}
