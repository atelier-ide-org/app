use super::*;
use crate::plugins::builtins::http::parse::parse;
use std::collections::BTreeMap;

fn variables(pairs: &[(&str, &str)]) -> Variables {
    let environment: BTreeMap<String, String> = pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    Variables::new(&environment, &[])
}

fn temp_dir(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-http-send-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_request_is_prepared_with_its_variables_filled() {
    let file = parse(
        "POST https://{{host}}/users?id={{id}}\nAuthorization: Bearer {{token}}\n\n{\"name\": \"{{name}}\"}\n",
    );
    let vars = variables(&[
        ("host", "api.test"),
        ("id", "7"),
        ("token", "t0k"),
        ("name", "Ann"),
    ]);
    let prepared = prepare(&file.requests[0], &vars, Path::new(".")).unwrap();
    assert_eq!(prepared.method, "POST");
    assert_eq!(prepared.url, "https://api.test/users?id=7");
    assert_eq!(
        prepared.headers,
        [("Authorization".to_string(), "Bearer t0k".to_string())]
    );
    assert_eq!(prepared.body.as_deref(), Some(&b"{\"name\": \"Ann\"}"[..]));
    assert_eq!(
        prepared.text(),
        "POST https://api.test/users?id=7\nAuthorization: Bearer t0k\n\n{\"name\": \"Ann\"}"
    );
}

#[test]
fn unknown_variables_stop_the_request_with_their_names() {
    let file = parse("GET https://{{host}}/{{path}}\nX-Id: {{host}}\n");
    let error = prepare(&file.requests[0], &variables(&[]), Path::new(".")).unwrap_err();
    assert!(error.contains("host, path"), "{error}");
}

#[test]
fn a_body_file_is_read_next_to_the_http_file() {
    let dir = temp_dir("body");
    std::fs::write(dir.join("raw.json"), "{\"id\": \"{{id}}\"}").unwrap();
    let file = parse(
        "POST https://x.test\n\n< ./raw.json\n###\nPOST https://x.test\n\n<@ ./raw.json\n###\nPOST https://x.test\n\n< ./missing.json\n",
    );
    let vars = variables(&[("id", "42")]);
    let raw = prepare(&file.requests[0], &vars, &dir).unwrap();
    assert_eq!(raw.body.as_deref(), Some(&b"{\"id\": \"{{id}}\"}"[..]));
    let filled = prepare(&file.requests[1], &vars, &dir).unwrap();
    assert_eq!(filled.body.as_deref(), Some(&b"{\"id\": \"42\"}"[..]));
    let missing = prepare(&file.requests[2], &vars, &dir).unwrap_err();
    assert!(missing.contains("./missing.json"), "{missing}");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn addresses_without_a_scheme_or_a_host_are_completed() {
    let none: Vec<(String, String)> = Vec::new();
    assert_eq!(
        absolute_url("https://x.test/a", &none).unwrap(),
        "https://x.test/a"
    );
    assert_eq!(
        absolute_url("localhost:8080/a", &none).unwrap(),
        "http://localhost:8080/a"
    );
    let host = vec![("host".to_string(), "example.com".to_string())];
    assert_eq!(
        absolute_url("/users", &host).unwrap(),
        "http://example.com/users"
    );
    assert!(absolute_url("/users", &none).is_err());
    assert!(absolute_url("", &none).is_err());
}

#[test]
fn a_bad_method_or_address_is_an_error_without_network() {
    let prepared = Prepared {
        method: "BAD METHOD".into(),
        url: "http://localhost/".into(),
        headers: Vec::new(),
        body: None,
    };
    assert!(send(&prepared).is_err());
    let prepared = Prepared {
        method: "GET".into(),
        url: "http://exa mple.com/".into(),
        headers: Vec::new(),
        body: None,
    };
    assert!(send(&prepared).is_err());
}

#[test]
fn json_bodies_are_indented_and_others_kept() {
    assert_eq!(
        pretty_body(
            "application/json; charset=utf-8",
            br#"{"b":1,"a":[true,null]}"#
        ),
        "{\n  \"b\": 1,\n  \"a\": [\n    true,\n    null\n  ]\n}"
    );
    // JSON sent as text is recognized too; broken JSON stays as it came.
    assert_eq!(pretty_body("text/plain", b"[1]"), "[\n  1\n]");
    assert_eq!(pretty_body("application/json", b"{broken"), "{broken");
    assert_eq!(pretty_body("text/html", b"<p>hi</p>"), "<p>hi</p>");
    assert_eq!(pretty_body("application/json", b""), "");
    let binary = pretty_body("image/png", &[0x89, b'P', b'N', b'G', 0, 0, 1]);
    assert!(binary.contains("7 B"), "{binary}");
}

#[test]
fn sizes_times_and_extensions_read_well() {
    assert_eq!(human_size(512), "512 B");
    assert_eq!(human_size(1536), "1.5 KB");
    assert_eq!(human_size(3 * 1024 * 1024), "3.0 MB");
    assert_eq!(human_time(Duration::from_millis(120)), "120 ms");
    assert_eq!(human_time(Duration::from_millis(1250)), "1.25 s");
    assert_eq!(extension("application/json", b""), "json");
    assert_eq!(extension("application/problem+json", b""), "json");
    assert_eq!(extension("text/plain", b"{\"a\": 1}"), "json");
    assert_eq!(extension("text/html; charset=utf-8", b""), "html");
    assert_eq!(extension("application/xml", b""), "xml");
    assert_eq!(extension("", b"hello"), "txt");
}

#[test]
fn headers_are_found_in_any_case() {
    let response = Response {
        status: 200,
        reason: "OK".into(),
        version: "HTTP/1.1".into(),
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: b"{}".to_vec(),
        truncated: false,
        elapsed: Duration::ZERO,
    };
    assert_eq!(response.content_type(), "application/json");
    assert_eq!(response.header("CONTENT-TYPE"), Some("application/json"));
    assert_eq!(response.header("accept"), None);
    assert_eq!(response.pretty_body(), "{}");
}
