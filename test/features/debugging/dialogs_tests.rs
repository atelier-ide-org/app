use super::*;

#[test]
fn the_fields_give_the_settings_of_a_breakpoint() {
    let breakpoint = Breakpoint {
        line: 4,
        condition: Some("x > 1".into()),
        hit_condition: None,
        log_message: Some("x = {x}".into()),
        disabled: false,
    };
    let fields = Fields::of(&breakpoint);
    assert!(fields.log);
    assert_eq!(fields.breakpoint(4), breakpoint);
    // Blank fields are none; a message is kept only while it is logged.
    let fields = Fields {
        condition: "  ".into(),
        hit_condition: " 3 ".into(),
        log: false,
        message: "kept aside".into(),
    };
    assert_eq!(
        fields.breakpoint(2),
        Breakpoint {
            line: 2,
            hit_condition: Some("3".into()),
            ..Breakpoint::default()
        }
    );
}

#[test]
fn the_summary_tells_what_a_breakpoint_does() {
    assert_eq!(summary(&Breakpoint::at(1)), "");
    let conditional = Breakpoint {
        condition: Some("n == 0".into()),
        ..Breakpoint::at(1)
    };
    assert!(summary(&conditional).contains("n == 0"));
}

#[test]
fn the_dialog_opens_on_the_breakpoint_asked_for() {
    let mut all = Breakpoints::default();
    let path = Path::new("/p/a.rs");
    all.toggle(path, 3);
    all.toggle(path, 9);
    let dialog = BreakpointsDialog::open(&all, Some((path, 9)));
    assert_eq!(dialog.selected, Some((path.to_path_buf(), 9)));
    // No breakpoint there: the first one.
    let dialog = BreakpointsDialog::open(&all, Some((path, 5)));
    assert_eq!(dialog.selected, Some((path.to_path_buf(), 3)));
    assert_eq!(
        BreakpointsDialog::open(&Breakpoints::default(), None).selected,
        None
    );
}

#[test]
fn a_process_is_found_by_any_word() {
    let local = Local {
        pid: 4242,
        name: "node.exe".into(),
        command: vec!["node".into(), "server.js".into()],
        exe: None,
        kind: Kind::Node,
    };
    let words = |text: &str| -> Vec<String> { text.split_whitespace().map(String::from).collect() };
    assert!(matches(&local, &words("")));
    assert!(matches(&local, &words("server 4242")));
    assert!(matches(&local, &words("node")));
    assert!(!matches(&local, &words("python")));
}
