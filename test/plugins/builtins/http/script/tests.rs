use super::*;

fn response(content_type: &str, body: &str) -> Response {
    Response {
        status: 201,
        reason: "Created".into(),
        version: "HTTP/1.1".into(),
        headers: vec![
            ("Content-Type".into(), content_type.into()),
            ("X-Id".into(), "7".into()),
        ],
        body: body.as_bytes().to_vec(),
        truncated: false,
        elapsed: Duration::ZERO,
    }
}

#[test]
fn the_glue_gives_the_script_the_response_the_client_and_the_globals() {
    let globals = BTreeMap::from([("token".to_string(), "old".to_string())]);
    let json = response("application/json; charset=utf-8", "{\"id\": 7}");
    let ctx = context(
        Some(&json),
        &BTreeMap::new(),
        &globals,
        Path::new("/tmp/out.json"),
    );
    assert_eq!(ctx["response"]["status"], 201);
    assert_eq!(ctx["response"]["json"], true);
    assert_eq!(ctx["response"]["body"], "{\"id\": 7}");
    assert_eq!(ctx["response"]["headers"][1][0], "X-Id");
    assert_eq!(ctx["globals"]["token"], "old");
    assert_eq!(ctx["out"], "/tmp/out.json");
    let program = glue("client.global.set(\"id\", response.body.id);", &ctx);
    // The context as a literal, the code inside a function, the report written at the end.
    assert!(program.starts_with("const __ctx = {"));
    assert!(program.contains("\nclient.global.set(\"id\", response.body.id);\n"));
    assert!(program.contains("global: {"));
    assert!(program.contains("test(name, fn)"));
    assert!(program.contains("assert(condition, message)"));
    assert!(program.contains("valueOf"));
    assert!(
        program
            .trim_end()
            .ends_with("writeFileSync(__ctx.out, JSON.stringify(__out));")
    );
    // A text body is not taken for JSON.
    let ctx = context(
        Some(&response("text/plain", "hello")),
        &BTreeMap::new(),
        &globals,
        Path::new("o"),
    );
    assert_eq!(ctx["response"]["json"], false);
    // A pre-request script has no response, but the variables.
    let variables = BTreeMap::from([("host".to_string(), "x.test".to_string())]);
    let ctx = context(None, &variables, &globals, Path::new("o"));
    assert!(ctx["response"].is_null());
    assert_eq!(ctx["variables"]["host"], "x.test");
}

#[test]
fn the_report_of_the_glue_is_read() {
    let report = Report::read(
        r#"{
          "globals": {"token": "abc", "n": 3},
          "variables": {"id": "1"},
          "tests": [
            {"name": "status", "passed": true, "message": null},
            {"name": "body", "passed": false, "message": "no id"}
          ],
          "logs": ["hello 1"],
          "error": null
        }"#,
    )
    .unwrap();
    assert_eq!(report.globals["token"], "abc");
    assert_eq!(report.globals["n"], "3");
    assert_eq!(report.variables["id"], "1");
    assert_eq!(report.score(), (1, 2));
    assert_eq!(report.tests[1].message.as_deref(), Some("no id"));
    assert_eq!(report.error, None);
    assert_eq!(report.text(), "✓ status\n✗ body: no id\n\nhello 1\n");
    assert!(Report::read("not json").is_err());
}

#[test]
fn the_reports_of_the_two_scripts_of_a_request_are_put_together() {
    let pre = Report {
        variables: BTreeMap::from([("a".to_string(), "1".to_string())]),
        logs: vec!["pre".into()],
        ..Report::default()
    };
    let handler = Report {
        globals: BTreeMap::from([("g".to_string(), "2".to_string())]),
        logs: vec!["post".into()],
        error: Some("boom".into()),
        ..Report::default()
    };
    let both = pre.then(handler);
    assert_eq!(both.logs, ["pre", "post"]);
    assert_eq!(both.globals["g"], "2");
    assert_eq!(both.variables["a"], "1");
    assert_eq!(both.error.as_deref(), Some("boom"));
}

#[test]
fn without_node_the_script_says_so_and_keeps_the_globals() {
    let globals = BTreeMap::from([("token".to_string(), "abc".to_string())]);
    let script = Script::Inline("client.log(1)".into());
    let report = run(
        None,
        &script,
        Path::new("."),
        None,
        &BTreeMap::new(),
        &globals,
    );
    assert_eq!(report.globals, globals);
    assert_eq!(report.error.as_deref(), Some(tr!("http.no_node")));
}

#[test]
fn a_script_file_is_read_next_to_the_http_file() {
    let dir = std::env::temp_dir().join(format!("atelier-http-script-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("check.js"), "client.log(2)").unwrap();
    assert_eq!(
        code(&Script::File("check.js".into()), &dir).unwrap(),
        "client.log(2)"
    );
    assert!(code(&Script::File("missing.js".into()), &dir).is_err());
    assert_eq!(code(&Script::Inline("x".into()), &dir).unwrap(), "x");
    let _ = std::fs::remove_dir_all(&dir);
}
