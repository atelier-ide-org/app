use super::*;
use crate::plugins::builtins::git::repo::tests::TempRepo;

struct NoHost(PathBuf);
impl Host for NoHost {
    fn root(&self) -> &Path {
        &self.0
    }
    fn active_file(&self) -> Option<PathBuf> {
        None
    }
    fn open_file(&mut self, _: PathBuf) {}
    fn open_project(&mut self, _: PathBuf) {}
    fn save_files(&mut self) -> bool {
        true
    }
    fn reload_files(&mut self) {}
    fn show_tool_window(&mut self, _: &'static ToolWindow) {}
    fn notify(&mut self, _: String) {}
}

fn plugin(t: &TempRepo) -> GitPlugin {
    let mut plugin = GitPlugin {
        repo: Some(t.repo.clone()),
        ..Default::default()
    };
    plugin.apply(load(&t.repo).unwrap());
    plugin
}

fn change(plugin: &GitPlugin, path: &str) -> Change {
    plugin
        .snap
        .changes
        .iter()
        .find(|c| c.path == path)
        .cloned()
        .unwrap()
}

fn commit(plugin: &mut GitPlugin, t: &TempRepo, message: &str) {
    let mut host = NoHost(t.repo.root.clone());
    plugin.message = message.into();
    plugin.commit(&mut host, false);
    let job = plugin.job.take().expect("a commit was started");
    job.handle.join().unwrap().unwrap();
}

const HEAD: &str = "1\n2\n3\n4\n5\n";
const NOW: &str = "1\ntwo\n3\n4\nfive\n";

#[test]
fn only_the_hunks_checked_are_committed() {
    let t = TempRepo::new("hunks");
    t.write("a.txt", HEAD);
    t.write("b.txt", "b\n");
    t.write("staged.txt", "s\n");
    t.commit_all("init");
    t.write("a.txt", NOW);
    t.write("b.txt", "B\n");
    // Staged before, but left out of the commit: it stays staged.
    t.write("staged.txt", "S\n");
    t.repo.run(&["add", "staged.txt"]).unwrap();
    let mut plugin = plugin(&t);
    plugin.set_included(&change(&plugin, "staged.txt"), false);
    let hunks = read_hunks_from(&t.repo, "a.txt", "a.txt");
    assert_eq!(hunks.len(), 2);
    let a = change(&plugin, "a.txt");
    plugin.set_hunk(&a, &hunks, hunks[1].key(), false);
    assert!(plugin.partial("a.txt"));
    assert!(plugin.included(&a));
    commit(&mut plugin, &t, "part of a");
    assert_eq!(
        t.repo.show("HEAD", "a.txt").unwrap(),
        "1\ntwo\n3\n4\n5\n",
        "the first hunk only"
    );
    assert_eq!(t.repo.show("HEAD", "b.txt").unwrap(), "B\n");
    assert_eq!(t.repo.show("HEAD", "staged.txt").unwrap(), "s\n");
    // The working tree is untouched; the rest of a.txt is still a change.
    assert_eq!(std::fs::read_to_string(t.repo.abs("a.txt")).unwrap(), NOW);
    let (_, changes) = t.repo.status().unwrap();
    let left: Vec<_> = changes.iter().map(|c| (c.path.as_str(), c.kind)).collect();
    assert_eq!(
        left,
        [("a.txt", Kind::Modified), ("staged.txt", Kind::Modified)]
    );
    let staged = t.repo.read(&["diff", "--cached", "--name-only"]).unwrap();
    assert_eq!(staged.trim(), "staged.txt");
    assert!(
        t.repo
            .read(&["diff", "--", "a.txt"])
            .unwrap()
            .contains("+five")
    );
}

#[test]
fn a_file_deleted_and_a_partial_file_go_in_one_commit() {
    let t = TempRepo::new("hunks-gone");
    t.write("a.txt", HEAD);
    t.write("gone.txt", "g\n");
    t.commit_all("init");
    t.write("a.txt", NOW);
    std::fs::remove_file(t.repo.abs("gone.txt")).unwrap();
    let mut plugin = plugin(&t);
    let hunks = read_hunks_from(&t.repo, "a.txt", "a.txt");
    let a = change(&plugin, "a.txt");
    plugin.set_hunk(&a, &hunks, hunks[0].key(), false);
    commit(&mut plugin, &t, "gone and part of a");
    assert_eq!(t.repo.show("HEAD", "a.txt").unwrap(), "1\n2\n3\n4\nfive\n");
    assert!(t.repo.show("HEAD", "gone.txt").is_none());
    let (_, changes) = t.repo.status().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].path, "a.txt");
}

#[test]
fn unchecking_every_hunk_leaves_the_file_out() {
    let t = TempRepo::new("hunks-none");
    t.write("a.txt", HEAD);
    t.commit_all("init");
    t.write("a.txt", NOW);
    let mut plugin = plugin(&t);
    let hunks = read_hunks_from(&t.repo, "a.txt", "a.txt");
    let a = change(&plugin, "a.txt");
    for hunk in &hunks {
        plugin.set_hunk(&a, &hunks, hunk.key(), false);
    }
    assert!(!plugin.included(&a));
    assert!(!plugin.partial("a.txt"), "the file is out, as a whole");
    // Checking one hunk of a file left out takes that hunk only.
    plugin.set_hunk(&a, &hunks, hunks[1].key(), true);
    assert!(plugin.included(&a));
    assert!(plugin.partial("a.txt"));
    commit(&mut plugin, &t, "the second hunk");
    assert_eq!(t.repo.show("HEAD", "a.txt").unwrap(), "1\n2\n3\n4\nfive\n");
}

#[test]
fn a_renamed_file_is_committed_in_part() {
    // Long enough that Git still sees a rename with two lines changed (half the lines alike).
    const OLD: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n";
    const NEW: &str = "1\ntwo\n3\n4\n5\n6\n7\n8\n9\nten\n";
    let t = TempRepo::new("hunks-renamed");
    t.write("old.txt", OLD);
    t.commit_all("init");
    t.repo.run(&["mv", "old.txt", "new.txt"]).unwrap();
    t.write("new.txt", NEW);
    t.repo.run(&["add", "new.txt"]).unwrap();
    let mut plugin = plugin(&t);
    let renamed = change(&plugin, "new.txt");
    assert_eq!(renamed.kind, Kind::Renamed);
    assert!(hunked(&renamed));
    let hunks = read_hunks_from(&t.repo, base_of(&renamed), "new.txt");
    assert_eq!(hunks.len(), 2, "compared with the old name in HEAD");
    plugin.set_hunk(&renamed, &hunks, hunks[1].key(), false);
    commit(&mut plugin, &t, "renamed, first hunk");
    assert_eq!(
        t.repo.show("HEAD", "new.txt").unwrap(),
        "1\ntwo\n3\n4\n5\n6\n7\n8\n9\n10\n"
    );
    assert!(t.repo.show("HEAD", "old.txt").is_none());
    assert_eq!(std::fs::read_to_string(t.repo.abs("new.txt")).unwrap(), NEW);
}

#[test]
fn hunks_clicked_in_a_diff_tab_are_the_ones_of_the_commit_window() {
    let t = TempRepo::new("hunks-diff-tab");
    t.write("a.txt", HEAD);
    t.commit_all("init");
    t.write("a.txt", NOW);
    let mut plugin = plugin(&t);
    let tab = plugin.checks.clone();
    let hunks = read_hunks_from(&t.repo, "a.txt", "a.txt");
    let keys: Vec<String> = hunks.iter().map(Hunk::key).collect();
    plugin.sync_checks();
    assert_eq!(tab.checked("a.txt", &keys[0]), Some(true));
    tab.toggle(Toggle {
        path: "a.txt".into(),
        key: keys[1].clone(),
        on: false,
        keys: keys.clone(),
    });
    plugin.sync_checks();
    assert!(plugin.partial("a.txt"), "the Commit tool window sees it");
    assert_eq!(tab.checked("a.txt", &keys[1]), Some(false));
    assert_eq!(tab.checked("a.txt", &keys[0]), Some(true));
    // Unchecked in the Commit tool window: the tab sees it.
    let a = change(&plugin, "a.txt");
    plugin.set_included(&a, false);
    plugin.sync_checks();
    assert_eq!(tab.checked("a.txt", &keys[0]), Some(false));
    assert_eq!(tab.checked("b.txt", &keys[0]), None);
}
