use super::*;

#[test]
fn the_defaults_are_intellij_s() {
    assert_eq!(
        defaults(),
        vec![
            Pattern::new(r"\btodo\b.*", false),
            Pattern::new(r"\bfixme\b.*", false)
        ]
    );
    let re = compile(&defaults());
    assert!(re.is_match("TODO: later"));
    assert!(re.is_match("a Fixme"));
    assert!(!re.is_match("todos"));
}

#[test]
fn each_pattern_keeps_its_case() {
    let re = compile(&[Pattern::new("HACK", true), Pattern::new("note", false)]);
    assert!(re.is_match("HACK"));
    assert!(!re.is_match("hack"));
    assert!(re.is_match("NOTE"));
}

#[test]
fn an_invalid_pattern_is_left_out_and_told() {
    let bad = Pattern::new("todo(", false);
    assert!(bad.error().is_some());
    assert!(Pattern::new("", false).error().is_none());
    let re = compile(&[bad, Pattern::new("fixme", false)]);
    assert!(re.is_match("fixme"));
    assert!(!compile(&[]).is_match("todo"));
}

#[test]
fn the_patterns_are_saved_as_json_and_read_back() {
    let list = vec![Pattern::new(r"\bhack\b.*", true)];
    let text = serde_json::to_string_pretty(&list).unwrap();
    assert_eq!(parse(&text), list);
    assert_eq!(parse(r#"[{"regex": "x"}]"#), vec![Pattern::new("x", false)]);
    assert_eq!(parse("not json"), defaults());
    assert_eq!(parse("[]"), Vec::<Pattern>::new());
}
