use super::*;

fn texts(line: &str, language: &str) -> Vec<String> {
    tokens(line, language)
        .iter()
        .map(|t| line[t.range.clone()].to_string())
        .collect()
}

#[test]
fn a_line_is_read_into_tokens() {
    assert_eq!(
        texts("if (a === \"x y\") { // done", "js"),
        ["if", "(", "a", "===", "\"x y\"", ")", "{"]
    );
    assert_eq!(
        texts("x = r\"a\\b\" + f'{y}'", "py"),
        ["x", "=", "r\"a\\b\"", "+", "f'{y}'"]
    );
    // A lifetime is no character.
    assert_eq!(texts("fn f<'a>(c: char) { 'x' }", "rs").len(), 13);
    let signs = tokens("a - -b", "js");
    assert_eq!(signs[1].kind, Kind::Op("-"));
    assert_eq!(signs[2].kind, Kind::Other);
    assert_eq!(tokens("a and b", "py")[1].kind, Kind::Op("and"));
}

#[test]
fn the_operands_of_an_operator_stop_at_what_binds_less() {
    let line = "if (x + 1 == y && z) {";
    let all = tokens(line, "js");
    let at = all.iter().position(|t| t.kind == Kind::Op("==")).unwrap();
    let (left, right) = operands(&all, at).unwrap();
    assert_eq!(&line[left], "x + 1");
    assert_eq!(&line[right], "y");
    let call = "f(a, b || c(d, e), g)";
    let all = tokens(call, "js");
    let at = all.iter().position(|t| t.kind == Kind::Op("||")).unwrap();
    let (left, right) = operands(&all, at).unwrap();
    assert_eq!((&call[left], &call[right]), ("b", "c(d, e)"));
}

#[test]
fn parts_are_split_at_the_top_level() {
    let line = "a && (b && c) && d";
    let all = tokens(line, "js");
    let parts: Vec<&str> = split_top(&all, 0, all.len() - 1, "&&")
        .into_iter()
        .map(|r| &line[r])
        .collect();
    assert_eq!(parts, ["a", "(b && c)", "d"]);
    assert_eq!(lowest_precedence("a + b * c", "js"), Some(9));
    assert_eq!(lowest_precedence("f(a || b)", "js"), None);
    assert_eq!(paren_if("a || b", 2, "js"), "(a || b)");
    assert_eq!(paren_if("a == b", 2, "js"), "a == b");
}

#[test]
fn conditions_are_negated() {
    assert_eq!(negate("a", "js"), "!a");
    assert_eq!(negate("!a.b()", "js"), "a.b()");
    assert_eq!(negate("!(a && b)", "js"), "a && b");
    assert_eq!(negate("a == b", "js"), "a != b");
    assert_eq!(negate("x + 1 < y", "rs"), "x + 1 >= y");
    assert_eq!(negate("a && b", "js"), "!(a && b)");
    assert_eq!(negate("a", "py"), "not a");
    assert_eq!(negate("not a", "py"), "a");
    assert_eq!(negate("a and b", "py"), "not (a and b)");
    assert_eq!(negate("a >= 1", "py"), "a < 1");
}

#[test]
fn brackets_are_matched_past_strings_and_comments() {
    let text = "f(\"(\", g(')')) // (\n";
    assert_eq!(matching_close(text, 1, "js"), Some(13));
    assert_eq!(matching_open(text, 13, "js"), Some(1));
    let rust = "fn f<'a>(x: &'a str) { '{' }";
    assert_eq!(matching_close(rust, 21, "rs"), Some(rust.len() - 1));
}

#[test]
fn blocks_are_indented_and_dedented() {
    assert_eq!(
        dedent_after_first("{\n        a\n    b", "    "),
        "{\n    a\nb"
    );
    assert_eq!(indent_after_first("x\na\n\nb", "  "), "x\n  a\n\n  b");
    assert_eq!(shift("  ", "      "), "    ");
    assert_eq!(indent_of("\t x"), "\t ");
}

#[test]
fn an_if_and_its_else_are_found() {
    let text = "if (a) {\n    x();\n} else {\n    y();\n}\n";
    let found = if_from(text, 0, "js").unwrap();
    assert_eq!(&text[found.condition.clone()], "a");
    assert_eq!(found.then_open, 7);
    let (keyword, open, close) = found.otherwise.unwrap();
    assert_eq!(&text[keyword..open], "else ");
    assert_eq!(close, text.len() - 2);
    // From the line of its `}`.
    let line = line_range(text, 18);
    assert_eq!(if_around(text, &line, "js"), Some(found));
    let rust = "if x > 1 {\n    a\n} else if y {\n    b\n}\n";
    let found = if_from(rust, 0, "rs").unwrap();
    assert_eq!(&rust[found.condition.clone()], "x > 1");
    assert!(found.else_if.is_some());
    assert_eq!(chain_end(rust, 0, "rs"), Some(rust.len() - 1));
    assert!(if_from("if let Some(x) = y {\n}\n", 0, "rs").is_none());
}

#[test]
fn a_python_if_and_its_blocks_are_found() {
    let text = "if a:\n    x()\n\n    y()\nelse:\n    z()\nw()\n";
    let found = py_if(text, &line_range(text, 0)).unwrap();
    assert_eq!(&text[found.condition.clone()], "a");
    assert_eq!(&text[found.body.clone()], "    x()\n\n    y()");
    let (_, other) = found.otherwise.unwrap();
    assert_eq!(&text[other], "    z()");
}
