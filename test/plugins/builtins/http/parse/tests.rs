use super::*;

const FILE: &str = "\
@host = localhost:8080
@token = secret

### List the users
GET http://{{host}}/users HTTP/1.1
Accept: application/json
// a comment between the headers
Authorization: Bearer {{token}}

###
# @name create
POST http://{{host}}/users
Content-Type: application/json

{
  \"name\": \"{{user}}\"
}


### Only an address
https://example.com/health

### The query on several lines
GET https://example.com/search
    ?q=atelier
    &page=2
Accept: */*
";

#[test]
fn requests_are_split_by_their_separators() {
    let file = parse(FILE);
    assert_eq!(file.requests.len(), 4);
    let lines: Vec<usize> = file.requests.iter().map(|r| r.line).collect();
    assert_eq!(lines, [4, 11, 20, 23]);
    assert_eq!(
        file.variables,
        [
            ("host".to_string(), "localhost:8080".to_string()),
            ("token".to_string(), "secret".to_string()),
        ]
    );
}

#[test]
fn a_request_has_its_method_address_version_headers_and_body() {
    let file = parse(FILE);
    let list = &file.requests[0];
    assert_eq!(list.name.as_deref(), Some("List the users"));
    assert_eq!(list.method, "GET");
    assert_eq!(list.url, "http://{{host}}/users");
    assert_eq!(list.version.as_deref(), Some("HTTP/1.1"));
    assert_eq!(
        list.headers,
        [
            ("Accept".to_string(), "application/json".to_string()),
            ("Authorization".to_string(), "Bearer {{token}}".to_string()),
        ]
    );
    assert_eq!(list.body, Body::None);

    let create = &file.requests[1];
    assert_eq!(create.name.as_deref(), Some("create"));
    assert_eq!(create.method, "POST");
    assert_eq!(create.version, None);
    // The blank lines after the body are not part of it.
    assert_eq!(
        create.body,
        Body::Text("{\n  \"name\": \"{{user}}\"\n}".to_string())
    );
    assert_eq!(create.title(), "create");
}

#[test]
fn an_address_alone_is_a_get() {
    let file = parse(FILE);
    let health = &file.requests[2];
    assert_eq!(health.method, "GET");
    assert_eq!(health.url, "https://example.com/health");
    assert_eq!(health.name.as_deref(), Some("Only an address"));
}

#[test]
fn the_query_goes_on_on_indented_lines() {
    let file = parse(FILE);
    let search = &file.requests[3];
    assert_eq!(search.url, "https://example.com/search?q=atelier&page=2");
    assert_eq!(search.headers, [("Accept".to_string(), "*/*".to_string())]);
}

#[test]
fn methods_are_read_in_any_case_and_the_name_has_several_forms() {
    let file = parse(
        "// @name=first\ndelete https://x.test/1\n###\n# @name   second\nPATCH https://x.test/2\n",
    );
    assert_eq!(file.requests[0].method, "DELETE");
    assert_eq!(file.requests[0].name.as_deref(), Some("first"));
    assert_eq!(file.requests[1].method, "PATCH");
    assert_eq!(file.requests[1].name.as_deref(), Some("second"));
    // Without a name, the method and the address.
    let file = parse("GET https://x.test/a");
    assert_eq!(file.requests[0].title(), "GET https://x.test/a");
}

#[test]
fn a_body_can_come_from_a_file() {
    let file = parse(
        "POST https://x.test\n\n< ./body.json\n###\nPUT https://x.test\n\n<@ data/{{name}}.json\n",
    );
    assert_eq!(
        file.requests[0].body,
        Body::File {
            path: "./body.json".into(),
            substitute: false
        }
    );
    assert_eq!(
        file.requests[1].body,
        Body::File {
            path: "data/{{name}}.json".into(),
            substitute: true
        }
    );
}

#[test]
fn response_handlers_are_left_out_of_the_body() {
    let text = "POST https://x.test\n\n{\"a\": 1}\n\n> {%\n  client.global.set(\"a\", 1);\n%}\n<> 2024-01-01T000000.200.json\n";
    let file = parse(text);
    assert_eq!(file.requests[0].body, Body::Text("{\"a\": 1}".into()));
    let file = parse("GET https://x.test\n\n> {% client.log(1) %}\n");
    assert_eq!(file.requests[0].body, Body::None);
}

#[test]
fn blocks_without_a_request_give_none() {
    let file = parse("# only comments\n\n###\n\n// nothing\n");
    assert!(file.requests.is_empty());
    // A method without an address is no request.
    assert!(parse("GET\n").requests.is_empty());
    assert!(parse("").requests.is_empty());
}

#[test]
fn the_request_at_a_line_is_the_one_whose_block_holds_it() {
    let file = parse(FILE);
    assert_eq!(file.at_line(0).map(|r| r.line), Some(4));
    assert_eq!(file.at_line(6).map(|r| r.line), Some(4));
    assert_eq!(file.at_line(10).map(|r| r.line), Some(11));
    assert_eq!(file.at_line(16).map(|r| r.line), Some(11));
    assert_eq!(file.at_line(26).map(|r| r.line), Some(23));
    assert_eq!(file.at_line(1000).map(|r| r.line), Some(23));
}

#[test]
fn windows_line_ends_are_read_too() {
    let file = parse("GET https://x.test/a HTTP/1.1\r\nAccept: a\r\n\r\nbody\r\n");
    let request = &file.requests[0];
    assert_eq!(request.url, "https://x.test/a");
    assert_eq!(request.headers, [("Accept".into(), "a".into())]);
    assert_eq!(request.body, Body::Text("body".into()));
}

#[test]
fn fill_puts_the_values_and_returns_the_unknown_names_once() {
    let lookup = |name: &str| (name == "a").then(|| "1".to_string());
    assert_eq!(fill("x{{a}}y{{ a }}", &lookup), ("x1y1".into(), vec![]));
    assert_eq!(
        fill("{{b}}/{{b}}/{{a}}", &lookup),
        ("{{b}}/{{b}}/1".into(), vec!["b".to_string()])
    );
    // Not closed: left as it is.
    assert_eq!(fill("x{{a", &lookup), ("x{{a".into(), vec![]));
    assert_eq!(fill("{{}}", &lookup), ("{{}}".into(), vec![String::new()]));
    assert_eq!(fill("no variable", &lookup), ("no variable".into(), vec![]));
}

#[test]
fn the_variables_of_the_file_win_over_the_environment() {
    let environment: BTreeMap<String, String> = [
        ("host".to_string(), "prod.test".to_string()),
        ("user".to_string(), "ann".to_string()),
    ]
    .into();
    let file = vec![
        ("host".to_string(), "local.test".to_string()),
        ("base".to_string(), "https://{{host}}/api".to_string()),
    ];
    let variables = Variables::new(&environment, &file);
    assert_eq!(variables.get("host").as_deref(), Some("local.test"));
    assert_eq!(variables.get("user").as_deref(), Some("ann"));
    // A variable made of others.
    assert_eq!(
        variables.substitute("{{base}}/users/{{user}}").0,
        "https://local.test/api/users/ann"
    );
    assert_eq!(variables.get("missing"), None);
}

#[test]
fn variables_that_refer_to_each_other_do_not_loop() {
    let file = vec![
        ("a".to_string(), "{{b}}".to_string()),
        ("b".to_string(), "{{a}}".to_string()),
    ];
    let variables = Variables::new(&BTreeMap::new(), &file);
    let (text, _) = variables.substitute("{{a}}");
    assert!(text.contains("{{"), "{text}");
}

#[test]
fn dynamic_variables_are_made_at_each_run() {
    let variables = Variables::default();
    let id = variables.get("$uuid").unwrap();
    assert_eq!(id.len(), 36);
    assert_eq!(id.as_bytes()[14], b'4');
    assert!(
        matches!(id.as_bytes()[19], b'8' | b'9' | b'a' | b'b'),
        "{id}"
    );
    assert_ne!(variables.get("$uuid"), Some(id));
    let timestamp: u64 = variables.get("$timestamp").unwrap().parse().unwrap();
    assert!(timestamp > 1_600_000_000);
    let number: u64 = variables.get("$randomInt").unwrap().parse().unwrap();
    assert!(number < 1000);
    assert!(variables.get("$isoTimestamp").unwrap().ends_with('Z'));
    assert_eq!(variables.get("$unknown"), None);
    // SAFETY: the name is the test's own.
    unsafe { std::env::set_var("ATELIER_HTTP_TEST_VARIABLE", "seen") };
    assert_eq!(
        variables
            .substitute("{{$processEnv ATELIER_HTTP_TEST_VARIABLE}}")
            .0,
        "seen"
    );
}

#[test]
fn iso_timestamps_are_utc_dates() {
    assert_eq!(iso_timestamp(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso_timestamp(951_782_400), "2000-02-29T00:00:00Z");
    assert_eq!(iso_timestamp(1_700_000_000), "2023-11-14T22:13:20Z");
}

#[test]
fn the_scripts_of_a_request_are_read() {
    let text = "\
### Log in
< {%
  request.variables.set(\"user\", \"ann\");
%}
POST https://x.test/login
Content-Type: application/json

{\"user\": \"{{user}}\"}

> {%
  client.test(\"ok\", () => client.assert(response.status === 200));
  client.global.set(\"token\", response.body.token);
%}

###
GET https://x.test/me
> ./check.js

###
< {% request.variables.set(\"a\", 1) %}
GET https://x.test/a
";
    let file = parse(text);
    let login = &file.requests[0];
    assert_eq!(
        login.pre_request,
        Some(Script::Inline(
            "request.variables.set(\"user\", \"ann\");".into()
        ))
    );
    assert_eq!(
        login.handler,
        Some(Script::Inline(
            "client.test(\"ok\", () => client.assert(response.status === 200));\n  client.global.set(\"token\", response.body.token);".into()
        ))
    );
    assert_eq!(login.body, Body::Text("{\"user\": \"{{user}}\"}".into()));
    assert_eq!(login.line, 4);
    // Right after the request line, without a blank line, and from a file.
    assert_eq!(
        file.requests[1].handler,
        Some(Script::File("./check.js".into()))
    );
    assert!(file.requests[1].headers.is_empty());
    assert_eq!(
        file.requests[2].pre_request,
        Some(Script::Inline("request.variables.set(\"a\", 1)".into()))
    );
    assert_eq!(file.requests[2].handler, None);
}
