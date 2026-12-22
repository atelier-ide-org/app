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

#[test]
fn a_commit_moves_to_its_new_place() {
    let mut items = vec!["a", "b", "c", "d"];
    move_item(&mut items, 3, 0);
    assert_eq!(items, ["d", "a", "b", "c"]);
    move_item(&mut items, 0, 2);
    assert_eq!(items, ["a", "b", "d", "c"]);
    move_item(&mut items, 1, 9);
    assert_eq!(items, ["a", "b", "d", "c"]);
}

#[test]
fn a_reword_starts_from_the_message() {
    let mut entries = vec![Entry::new("h", "Subject", "Subject\n\nBody\n")];
    set_action(&mut entries, 0, Action::Reword);
    assert_eq!(entries[0].edited, "Subject\n\nBody");
    set_action(&mut entries, 0, Action::Drop);
    assert_eq!(entries[0].action, Action::Drop);
}

/// Opens both dialogs from the log of a repository and draws them: nothing may panic.
#[test]
fn the_rebase_and_pick_dialogs_render() {
    let t = TempRepo::new("rebase-dialogs");
    t.write("a.txt", "a\n");
    t.commit_all("first");
    t.write("a.txt", "a\nb\n");
    t.commit_all("second");
    t.write("a.txt", "A\nb\n");
    t.commit_all("third");
    let mut plugin = GitPlugin {
        repo: Some(t.repo.clone()),
        ..Default::default()
    };
    plugin.apply(load(&t.repo).unwrap());
    plugin.log.rows = t.repo.log(&plugin.log.query).unwrap();
    let first = plugin.log.rows.last().unwrap().hash.clone();
    let second = plugin.log.rows[1].hash.clone();
    plugin.open_rebase(first);
    let editor = plugin.rebase.as_mut().expect("the rebase dialog opens");
    assert_eq!(editor.base, None, "from the root");
    assert_eq!(editor.entries.len(), 3);
    editor.selected = 1;
    set_action(&mut editor.entries, 1, Action::Reword);
    plugin.open_picker(
        second,
        Change {
            path: "a.txt".into(),
            orig: None,
            kind: Kind::Modified,
        },
    );
    assert_eq!(plugin.picker.as_ref().map(|p| p.hunks.len()), Some(1));
    let mut host = NoHost(t.repo.root.clone());
    let ctx = egui::Context::default();
    ui::install(&ctx, ui::theme_by_index(0), 14.0);
    for _ in 0..2 {
        ctx.run_ui(Default::default(), |ui| {
            let ctx = &ui.ctx().clone();
            plugin.windows(ctx, &mut host);
        })
        .drop_without_applying_deltas();
    }
    assert!(plugin.rebase.is_some() && plugin.picker.is_some());
}
