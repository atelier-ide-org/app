use super::*;
use crate::plugins::builtin::EditorSnapshot;

#[derive(Default)]
struct FakeHost {
    root: PathBuf,
    editor: Option<(PathBuf, usize)>,
    run: Option<(String, String, String)>,
    unsaved: bool,
    saved: usize,
    balloons: Vec<(String, bool)>,
    opened: Vec<(PathBuf, usize)>,
    shown: Vec<&'static str>,
}

impl Host for FakeHost {
    fn root(&self) -> &Path {
        &self.root
    }
    fn active_file(&self) -> Option<PathBuf> {
        self.editor.as_ref().map(|(path, _)| path.clone())
    }
    fn open_file(&mut self, _: PathBuf) {}
    fn open_at(&mut self, path: PathBuf, line: usize, _: usize, _: usize) {
        self.opened.push((path, line));
    }
    fn editor_state(&self) -> Option<EditorSnapshot> {
        let (path, line) = self.editor.clone()?;
        Some(EditorSnapshot {
            path: Some(path),
            language: "rs".into(),
            line,
            column: 1,
            selection: None,
        })
    }
    fn selected_run(&self) -> Option<(String, String, String)> {
        self.run.clone()
    }
    fn open_project(&mut self, _: PathBuf) {}
    fn save_files(&mut self) -> bool {
        self.saved += 1;
        !self.unsaved
    }
    fn reload_files(&mut self) {}
    fn show_tool_window(&mut self, tool: &'static ToolWindow) {
        self.shown.push(tool.id);
    }
    fn notify(&mut self, _: String) {}
    fn balloon(&mut self, _: &str, text: String, error: bool) {
        self.balloons.push((text, error));
    }
}

fn ids(commands: &[Command]) -> Vec<&'static str> {
    commands.iter().map(|c| c.id).collect()
}

#[test]
fn the_target_is_the_configuration_and_the_caret() {
    let mut host = FakeHost {
        root: "/p".into(),
        editor: Some(("/p/src/main.rs".into(), 12)),
        ..FakeHost::default()
    };
    let found = target(&host);
    assert_eq!(found.root, Path::new("/p"));
    assert_eq!(found.config, None);
    assert_eq!(found.file.as_deref(), Some(Path::new("/p/src/main.rs")));
    // The caret is 1-based in the editor.
    assert_eq!(found.line, Some(11));

    host.run = Some(("demo".into(), "cargo run --bin demo".into(), "app".into()));
    let config = target(&host).config.expect("the chosen configuration");
    assert_eq!(config.name, "demo");
    assert_eq!(config.command, "cargo run --bin demo");
    assert_eq!(config.dir, "app");

    host.editor = None;
    let found = target(&host);
    assert_eq!((found.file, found.line), (None, None));
}

/// The IDE keeps its paths canonical (`\\?\C:\…`), the adapters know the simple ones.
#[cfg(windows)]
#[test]
fn the_paths_of_the_target_are_simple() {
    let host = FakeHost {
        root: r"\\?\C:\p".into(),
        editor: Some((r"\\?\C:\p\src\main.rs".into(), 1)),
        ..FakeHost::default()
    };
    let found = target(&host);
    assert_eq!(found.root, Path::new(r"C:\p"));
    assert_eq!(found.file.as_deref(), Some(Path::new(r"C:\p\src\main.rs")));

    let mut plugin = DebuggingPlugin::default();
    let mut host = FakeHost::default();
    plugin.toggle_breakpoint(Path::new(r"\\?\C:\p\a.rs"), 2, &mut host);
    assert!(
        plugin
            .breakpoints
            .all()
            .contains_key(Path::new(r"C:\p\a.rs"))
    );
    assert_eq!(plugin.breakpoints(Path::new(r"\\?\C:\p\a.rs"), "").len(), 1);
    assert!(same_file(Path::new(r"C:\p\a.rs"), Path::new("c:/P/a.rs")));
}

#[test]
fn what_cannot_be_debugged_is_refused() {
    let mut plugin = DebuggingPlugin::default();
    let mut host = FakeHost::default();
    plugin.run_command("debug", &mut host);
    assert_eq!(host.saved, 1);
    assert_eq!(host.balloons.len(), 1);
    assert!(host.balloons[0].1);
    assert!(plugin.session.is_none() && plugin.last.is_none());
    assert!(host.shown.is_empty());

    // The save said why it failed: nothing more is told.
    host.unsaved = true;
    plugin.run_command("debug", &mut host);
    assert_eq!(host.balloons.len(), 1);
    // Nothing to run again.
    plugin.run_command("rerun", &mut host);
    assert_eq!(host.saved, 2);
}

#[test]
fn the_commands_are_those_of_the_state() {
    let mut plugin = DebuggingPlugin::default();
    assert_eq!(
        ids(&plugin.commands()),
        [
            "debug",
            "toggle_breakpoint",
            "view_breakpoints",
            "attach",
            "mute_breakpoints"
        ]
    );
    assert!(plugin.commands()[0].label.ends_with("F9"));
    assert!(!plugin.is_live() && !plugin.is_stopped());
    // Without a program, the commands of one do nothing.
    let mut host = FakeHost::default();
    for id in [
        "stop",
        "resume",
        "pause",
        "step_over",
        "step_into",
        "step_out",
    ] {
        plugin.run_command(id, &mut host);
    }
    assert!(host.balloons.is_empty() && host.opened.is_empty());
    let gutter = plugin.gutter_commands(Path::new("/p/notes.txt"));
    assert_eq!(ids(&gutter)[0], "toggle_breakpoint");
}

#[test]
fn the_breakpoints_are_those_of_the_document() {
    let path = Path::new("/p/a.rs");
    let text = "fn a() {}\nfn b() {}\n";
    let mut plugin = DebuggingPlugin::default();
    let mut host = FakeHost {
        editor: Some((path.to_path_buf(), 2)),
        ..FakeHost::default()
    };
    assert!(plugin.breakpoints(path, text).is_empty());
    plugin.toggle_breakpoint(path, 0, &mut host);
    // At the caret, whose line is 1-based.
    plugin.run_command("toggle_breakpoint", &mut host);
    let set = |line| BreakMark {
        line,
        state: BreakState::Set,
        kind: BreakKind::Line,
    };
    assert_eq!(plugin.breakpoints(path, text), [set(0), set(1)]);
    assert!(plugin.breakpoints(Path::new("/p/b.rs"), text).is_empty());
    // They follow their lines.
    let longer = format!("// new\n{text}");
    assert_eq!(plugin.breakpoints(path, &longer), [set(1), set(2)]);
    plugin.toggle_breakpoint(path, 1, &mut host);
    assert_eq!(plugin.breakpoints(path, &longer), [set(2)]);
    // No program is stopped anywhere.
    assert_eq!(plugin.execution_line(path), None);
}

#[test]
fn a_breakpoint_is_turned_off_from_the_gutter_and_all_are_muted() {
    let path = Path::new("/p/a.rs");
    let text = "fn a() {}\nfn b() {}\n";
    let mut plugin = DebuggingPlugin::default();
    let mut host = FakeHost {
        editor: Some((path.to_path_buf(), 2)),
        ..FakeHost::default()
    };
    plugin.toggle_breakpoint(path, 1, &mut host);
    plugin.caret = Some((path.to_path_buf(), 1));
    let mark = |state| BreakMark {
        line: 1,
        state,
        kind: BreakKind::Line,
    };
    // The menu of the gutter offers to turn off the breakpoint of the caret.
    assert!(ids(&plugin.gutter_commands(path)).contains(&"disable_breakpoint"));
    plugin.run_command("disable_breakpoint", &mut host);
    assert_eq!(plugin.breakpoints(path, text), [mark(BreakState::Disabled)]);
    assert!(ids(&plugin.gutter_commands(path)).contains(&"enable_breakpoint"));
    assert!(plugin.told_all().is_empty());
    plugin.run_command("enable_breakpoint", &mut host);
    assert_eq!(plugin.breakpoints(path, text), [mark(BreakState::Set)]);
    assert_eq!(plugin.told_all().len(), 1);
    // Muted, none is told, and each keeps whether it is on.
    plugin.run_command("mute_breakpoints", &mut host);
    assert_eq!(plugin.breakpoints(path, text), [mark(BreakState::Muted)]);
    assert!(plugin.told_all().is_empty());
    plugin.run_command("mute_breakpoints", &mut host);
    assert_eq!(plugin.breakpoints(path, text), [mark(BreakState::Set)]);
}
