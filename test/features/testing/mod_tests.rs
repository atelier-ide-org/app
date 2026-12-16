use super::*;

const TEXT: &str =
    "#[cfg(test)]\nmod tests {\n    #[test]\n    fn a() {}\n    #[test]\n    fn b() {}\n}\n";

fn case(name: &str, status: Status) -> Case {
    Case {
        shown: vec!["tests".into(), name.into()],
        file: Some("src/lib.rs".into()),
        path: vec!["tests".into(), name.into()],
        id: format!("tests::{name}"),
        status,
        seconds: None,
        message: String::new(),
        line: None,
    }
}

#[test]
fn the_icons_tell_how_the_tests_went() {
    let path = Path::new("src/lib.rs");
    let mut plugin = TestingPlugin::default();
    let states = |plugin: &mut TestingPlugin| {
        let marks = plugin.run_marks(path, "rs", TEXT);
        marks.iter().map(|m| (m.line, m.state)).collect::<Vec<_>>()
    };
    use RunState::{Failed, New, Passed};
    assert_eq!(states(&mut plugin), [(1, New), (3, New), (5, New)]);
    let known = plugin.statuses.entry(path.to_path_buf()).or_default();
    known.insert(vec!["tests".into(), "a".into()], Status::Passed);
    plugin.revision += 1;
    assert_eq!(states(&mut plugin), [(1, Passed), (3, Passed), (5, New)]);
    let known = plugin.statuses.entry(path.to_path_buf()).or_default();
    known.insert(vec!["tests".into(), "b".into()], Status::Failed);
    plugin.revision += 1;
    assert_eq!(states(&mut plugin), [(1, Failed), (3, Passed), (5, Failed)]);
    assert!(plugin.applies_to(path));
    assert!(!plugin.applies_to(Path::new("other.rs")));
}

#[test]
fn many_failures_run_their_files() {
    let few = [case("a", Status::Failed), case("b", Status::Failed)];
    let some = picks(&few.iter().collect::<Vec<_>>());
    assert_eq!(some.len(), 2);
    assert_eq!(some[0].id.as_deref(), Some("tests::a"));
    let many: Vec<Case> = (0..=MAX_PICKS)
        .map(|n| case(&n.to_string(), Status::Failed))
        .collect();
    let whole = picks(&many.iter().collect::<Vec<_>>());
    assert_eq!(whole.len(), 1);
    assert!(whole[0].path.is_empty());
}

/// The IDE keeps its paths canonical (`\\?\C:\…`), the runners write them simply.
#[cfg(windows)]
#[test]
fn a_canonical_path_has_the_results_of_the_simple_one() {
    let mut plugin = TestingPlugin::default();
    let known = plugin.statuses.entry(r"C:\app\src\lib.rs".into());
    known
        .or_default()
        .insert(vec!["tests".into(), "a".into()], Status::Passed);
    let path = Path::new(r"\\?\C:\app\src\lib.rs");
    let marks = plugin.run_marks(path, "rs", TEXT);
    assert_eq!(marks[1].state, RunState::Passed);
    assert_eq!(plugin.targets_of(path).len(), 3);
}
