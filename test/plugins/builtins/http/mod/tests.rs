use super::*;

#[test]
fn http_and_rest_files_are_its_own() {
    assert!(is_http(Path::new("api/users.http")));
    assert!(is_http(Path::new("API.REST")));
    assert!(!is_http(Path::new("http")));
    assert!(!is_http(Path::new("notes.txt")));
    assert_eq!(crate::project::language(Path::new("a.http")), "http");
    assert_eq!(crate::project::language(Path::new("a.rest")), "http");
    assert_eq!(crate::editor::comment_prefix("http"), Some("#"));
}

#[test]
fn the_plugin_colors_http_and_brings_its_window() {
    let plugin = HttpPlugin::default();
    assert_eq!(plugin.languages(), ["http"]);
    assert_eq!(plugin.tool_windows()[0].id, "http.client");
    assert!(
        syntect::parsing::SyntaxDefinition::load_from_str(SYNTAX, true, None).is_ok(),
        "the syntax of .http files loads"
    );
    assert!(plugin.file_icon_for(Path::new("a.http")).is_some());
}

#[test]
fn each_request_line_gets_a_run_icon() {
    let mut plugin = HttpPlugin::default();
    let text = "@host = x.test\n\n### List\nGET https://{{host}}/a\n\n###\n# @name create\nPOST https://{{host}}/b\n";
    let marks = plugin.run_marks(Path::new("api.http"), "http", text);
    let lines: Vec<usize> = marks.iter().map(|m| m.line).collect();
    assert_eq!(lines, [3, 7]);
    assert!(marks.iter().all(|m| m.state == RunState::New));
    assert!(marks[1].label.contains("create"), "{}", marks[1].label);
    // Other files have none, nor the commands of the gutter.
    assert!(
        plugin
            .run_marks(Path::new("main.rs"), "rs", "GET https://x.test")
            .is_empty()
    );
    assert!(plugin.gutter_commands(Path::new("main.rs")).is_empty());
    // Run, Run All, Import from cURL and Copy as cURL.
    assert_eq!(plugin.gutter_commands(Path::new("api.http")).len(), 4);
}

#[test]
fn ctrl_enter_runs_the_request_and_is_bound_to_nothing_else() {
    assert_eq!(
        crate::keymap::default_keys("http.run_request"),
        "Ctrl+Enter"
    );
    assert_eq!(
        crate::keymap::command_action("http", "http.run"),
        Some("http.run_request")
    );
}

#[test]
fn the_state_of_the_last_run_shows_on_its_line() {
    let mut plugin = HttpPlugin::default();
    let path = Path::new("api.http");
    let text = "GET https://x.test/a\n###\nGET https://x.test/b\n";
    let exchange = |id, line, outcome| Exchange {
        id,
        path: path.to_path_buf(),
        line,
        title: String::new(),
        method: "GET".into(),
        url: String::new(),
        request: String::new(),
        outcome,
        script: None,
    };
    let response = |status| {
        Box::new(Response {
            status,
            reason: String::new(),
            version: String::new(),
            headers: Vec::new(),
            body: Vec::new(),
            truncated: false,
            elapsed: Duration::ZERO,
        })
    };
    plugin
        .history
        .push(exchange(1, 0, Outcome::Failed("x".into())));
    plugin
        .history
        .push(exchange(2, 0, Outcome::Done(response(200), String::new())));
    plugin
        .history
        .push(exchange(3, 2, Outcome::Done(response(404), String::new())));
    let states: Vec<RunState> = plugin
        .run_marks(path, "http", text)
        .iter()
        .map(|m| m.state)
        .collect();
    assert_eq!(states, [RunState::Passed, RunState::Failed]);
    plugin.history.push(exchange(4, 2, Outcome::Running));
    let states: Vec<RunState> = plugin
        .run_marks(path, "http", text)
        .iter()
        .map(|m| m.state)
        .collect();
    assert_eq!(states, [RunState::Passed, RunState::Running]);
}
