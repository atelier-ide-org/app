use super::*;

fn header<'a>(curl: &'a Curl, name: &str) -> Option<&'a str> {
    curl.headers
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

#[test]
fn a_bash_command_gives_its_method_url_headers_and_body() {
    let curl = parse(
        "curl -X PUT 'https://api.test/users/1' \\\n  -H 'Content-Type: application/json' \\\n  -H \"Authorization: Bearer abc\" \\\n  --data-raw '{\"name\": \"Ann\"}'",
    )
    .unwrap();
    assert_eq!(curl.method, "PUT");
    assert_eq!(curl.url, "https://api.test/users/1");
    assert_eq!(header(&curl, "content-type"), Some("application/json"));
    assert_eq!(header(&curl, "authorization"), Some("Bearer abc"));
    assert_eq!(
        curl.body,
        Some(CurlBody::Text("{\"name\": \"Ann\"}".into()))
    );
    assert_eq!(
        to_http(&curl),
        "PUT https://api.test/users/1\nContent-Type: application/json\nAuthorization: Bearer abc\n\n{\n  \"name\": \"Ann\"\n}\n"
    );
}

#[test]
fn data_makes_a_post_of_a_form_unless_said_otherwise() {
    let curl = parse("curl https://x.test/login -d user=ann -d pass=1").unwrap();
    assert_eq!(curl.method, "POST");
    assert_eq!(curl.body, Some(CurlBody::Text("user=ann&pass=1".into())));
    assert_eq!(
        header(&curl, "Content-Type"),
        Some("application/x-www-form-urlencoded")
    );
    // With -G the data goes in the query.
    let curl = parse("curl -G https://x.test/search?a=1 --data q=b").unwrap();
    assert_eq!(curl.method, "GET");
    assert_eq!(curl.url, "https://x.test/search?a=1&q=b");
    assert_eq!(curl.body, None);
    // A file.
    let curl = parse("curl https://x.test --data-binary @body.json").unwrap();
    assert_eq!(curl.body, Some(CurlBody::File("body.json".into())));
    assert!(to_http(&curl).ends_with("\n< body.json\n"));
}

#[test]
fn json_user_and_stuck_options_are_understood() {
    let curl =
        parse("curl --json '{\"a\":1}' -uann:secret -XPATCH --url=https://x.test -sSL").unwrap();
    assert_eq!(curl.method, "PATCH");
    assert_eq!(curl.url, "https://x.test");
    assert_eq!(header(&curl, "Content-Type"), Some("application/json"));
    assert_eq!(header(&curl, "Accept"), Some("application/json"));
    // base64 of `ann:secret`.
    assert_eq!(
        header(&curl, "Authorization"),
        Some("Basic YW5uOnNlY3JldA==")
    );
    assert_eq!(basic("a"), "Basic YQ==");
    assert_eq!(basic("ab"), "Basic YWI=");
    assert_eq!(basic("abc"), "Basic YWJj");
}

#[test]
fn bash_ansi_strings_are_unescaped() {
    let curl = parse("curl 'https://x.test' --data-raw $'{\"a\":\"it\\'s\\nok\"}'").unwrap();
    assert_eq!(
        curl.body,
        Some(CurlBody::Text("{\"a\":\"it's\nok\"}".into()))
    );
}

#[test]
fn a_powershell_command_is_read_with_its_quotes_and_backticks() {
    let curl = parse(
        "curl.exe -X POST \"https://x.test/a\" `\n  -H 'X-Name: it''s' `\n  -d \"{`\"a`\": 1}\"",
    )
    .unwrap();
    assert_eq!(curl.method, "POST");
    assert_eq!(curl.url, "https://x.test/a");
    assert_eq!(header(&curl, "X-Name"), Some("it's"));
    assert_eq!(curl.body, Some(CurlBody::Text("{\"a\": 1}".into())));
}

#[test]
fn a_cmd_command_as_a_browser_copies_it_is_read() {
    let curl = parse(
        "curl ^\"https://x.test/a^\" ^\r\n  -H ^\"accept: */*^\" ^\r\n  --data-raw ^\"^{^\\^\"a^\\^\":1^}^\"",
    )
    .unwrap();
    assert_eq!(curl.url, "https://x.test/a");
    assert_eq!(header(&curl, "accept"), Some("*/*"));
    assert_eq!(curl.body, Some(CurlBody::Text("{\"a\":1}".into())));
    assert_eq!(curl.method, "POST");
}

#[test]
fn what_is_not_a_curl_command_or_has_no_url_is_refused() {
    assert!(parse("wget https://x.test").is_err());
    assert!(parse("curl -X POST").is_err());
    assert!(parse("").is_err());
    assert!(parse("curl -F file=@a.png https://x.test").is_err());
}

#[test]
fn a_request_is_copied_as_a_curl_command() {
    let headers = vec![("Authorization".to_string(), "Bearer it's".to_string())];
    assert_eq!(
        to_curl("GET", "https://x.test/a?b=1", &[], None),
        "curl 'https://x.test/a?b=1'"
    );
    assert_eq!(
        to_curl("POST", "https://x.test", &headers, Some("{\"a\": 1}")),
        "curl https://x.test \\\n  -H 'Authorization: Bearer it'\\''s' \\\n  --data-raw '{\"a\": 1}'"
    );
    assert_eq!(
        to_curl("DELETE", "https://x.test/1", &[], None),
        "curl https://x.test/1 \\\n  -X DELETE"
    );
    // What it writes reads back the same.
    let curl = parse(&to_curl("PUT", "https://x.test", &headers, Some("a b"))).unwrap();
    assert_eq!(curl.method, "PUT");
    assert_eq!(header(&curl, "Authorization"), Some("Bearer it's"));
    assert_eq!(curl.body, Some(CurlBody::Text("a b".into())));
}
