use super::*;
use crate::languages::lsp::workspace::apply_text_edits;

fn kept(origin: usize, text: &str) -> NewParameter {
    NewParameter {
        origin: Some(origin),
        text: text.into(),
        value: String::new(),
    }
}

fn added(text: &str, value: &str) -> NewParameter {
    NewParameter {
        origin: None,
        text: text.into(),
        value: value.into(),
    }
}

fn strings(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn pieces(inner: &str, angles: bool, rust: bool) -> Vec<&str> {
    split_list(inner, angles, rust)
        .into_iter()
        .map(|r| &inner[r])
        .collect()
}

/// The text after the edits of the declaration and of every call to it in the same text.
fn change(text: &str, at: usize, grammar: Grammar, plan: &Plan) -> String {
    let declaration = declaration_at(text, at, grammar).expect("a declaration");
    let mut edits = declaration_edits(text, &declaration, plan);
    let name = &declaration.name;
    let mut from = 0;
    while let Some(found) = text[from..].find(name.as_str()) {
        let start = from + found;
        from = start + name.len();
        let before = text[..start].chars().next_back();
        let after = text[from..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        if start == declaration.name_range.start || word(before) || word(after) {
            continue;
        }
        edits.extend(usage_edits(text, start..from, &declaration, plan));
    }
    apply_text_edits(text, &edits).expect("edits that fit")
}

#[test]
fn names_of_parameters_skip_their_modifiers() {
    assert_eq!(parameter_name("mut count: usize"), "count");
    assert_eq!(parameter_name("...rest"), "rest");
    assert_eq!(parameter_name("private readonly id: string"), "id");
    assert_eq!(parameter_name("x = 1"), "x");
    assert_eq!(parameter_name("{ a, b }"), "");
}

#[test]
fn lists_split_on_the_commas_outside_brackets_and_strings() {
    assert_eq!(
        pieces("a, f(b, c), [d, e], \"x, y\", { k: 1, l: 2 }", false, false),
        vec!["a", "f(b, c)", "[d, e]", "\"x, y\"", "{ k: 1, l: 2 }"]
    );
    // The types of parameters have their own commas.
    assert_eq!(
        pieces("map: HashMap<K, V>, f: impl Fn(u8) -> u8", true, true),
        vec!["map: HashMap<K, V>", "f: impl Fn(u8) -> u8"]
    );
    // A lifetime is not a string; a char is.
    assert_eq!(
        pieces("s: &'a str, c: char", true, true),
        vec!["s: &'a str", "c: char"]
    );
    assert_eq!(pieces("',', x", false, true), vec!["','", "x"]);
    // An arrow function as a default value is not a closing angle.
    assert_eq!(
        pieces("f = () => 1, g: Array<number>", true, false),
        vec!["f = () => 1", "g: Array<number>"]
    );
    assert_eq!(pieces("a, b,", false, false), vec!["a", "b"]);
    assert!(pieces("  ", false, false).is_empty());
    assert_eq!(
        pieces("a /* x, y */, b // c, d\n", false, false),
        vec!["a /* x, y */", "b // c, d"]
    );
}

#[test]
fn a_list_keeps_its_layout() {
    assert_eq!(rewrite_list("a, b", &strings(&["b", "a"])), "b, a");
    let multi = "\n    a: u32,\n    b: u32,\n";
    assert_eq!(
        rewrite_list(multi, &strings(&["b: u32", "c: bool", "a: u32"])),
        "\n    b: u32,\n    c: bool,\n    a: u32,\n"
    );
    let no_trailing = "\n  a,\n  b\n";
    assert_eq!(
        rewrite_list(no_trailing, &strings(&["b", "a"])),
        "\n  b,\n  a\n"
    );
}

#[test]
fn the_arguments_of_a_call_are_found_after_type_arguments() {
    let text = "parse::<u32>(a, (b))";
    let inner = call_arguments(text, 5, true).unwrap();
    assert_eq!(&text[inner], "a, (b)");
    let text = "make<string>(\")\", x);";
    let inner = call_arguments(text, 4, false).unwrap();
    assert_eq!(&text[inner], "\")\", x");
    assert!(call_arguments("let f = make;", 12, false).is_none());
}

#[test]
fn arguments_follow_their_parameters() {
    let plan = Plan {
        name: "f".into(),
        parameters: vec![kept(2, "c"), kept(0, "a"), added("d", "0")],
    };
    assert_eq!(
        arguments_for(&strings(&["x", "y", "z"]), &plan, 3, 0, "undefined"),
        strings(&["z", "x", "0"])
    );
    // An argument the call does not give stays out at the end, is a placeholder before another.
    let plan = Plan {
        name: "f".into(),
        parameters: vec![kept(1, "b"), kept(0, "a"), added("c", "")],
    };
    assert_eq!(
        arguments_for(&strings(&["x"]), &plan, 2, 0, "undefined"),
        strings(&["undefined", "x"])
    );
    // The receiver of `Type::method(x, …)` stays first; extra arguments stay last.
    let plan = Plan {
        name: "f".into(),
        parameters: vec![kept(1, "b"), kept(0, "a")],
    };
    assert_eq!(
        arguments_for(&strings(&["self_", "1", "2"]), &plan, 2, 1, "todo!()"),
        strings(&["self_", "2", "1"])
    );
    assert_eq!(
        arguments_for(&strings(&["1", "2", "3"]), &plan, 2, 0, "undefined"),
        strings(&["2", "1", "3"])
    );
}

#[test]
fn a_javascript_function_and_its_calls_change() {
    let text = "function area(width, height = 1) {\n  return width * height;\n}\narea(2, 3);\nconst s = area(4);\n";
    let plan = Plan {
        name: "surface".into(),
        parameters: vec![kept(1, "h = 1"), kept(0, "w"), added("unit", "'m'")],
    };
    assert_eq!(
        change(text, 10, Grammar::JavaScript, &plan),
        "function surface(h = 1, w, unit) {\n  return w * h;\n}\nsurface(3, 2, 'm');\nconst s = surface(undefined, 4, 'm');\n"
    );
}

#[test]
fn an_arrow_function_is_found_from_its_variable() {
    let text = "const add = (a: number, b: number): number => a + b;\nadd(1, 2);\n";
    let declaration = declaration_at(text, 7, Grammar::TypeScript).unwrap();
    assert_eq!(declaration.name, "add");
    assert_eq!(declaration.parameters.len(), 2);
    let plan = Plan {
        name: "add".into(),
        parameters: vec![kept(1, "b: number")],
    };
    assert_eq!(
        change(text, 7, Grammar::TypeScript, &plan),
        "const add = (b: number): number => a + b;\nadd(2);\n"
    );
}

#[test]
fn the_body_of_a_function_is_not_its_declaration() {
    let text = "function outer(a) {\n  inner(a);\n}\n";
    assert!(declaration_at(text, 24, Grammar::JavaScript).is_none());
    assert!(declaration_at(text, 16, Grammar::JavaScript).is_some());
}

#[test]
fn a_shorthand_property_keeps_its_key() {
    let text = "function make(id) {\n  return { id };\n}\n";
    let plan = Plan {
        name: "make".into(),
        parameters: vec![kept(0, "key")],
    };
    assert_eq!(
        change(text, 10, Grammar::JavaScript, &plan),
        "function make(key) {\n  return { id: key };\n}\n"
    );
}

#[test]
fn a_rust_method_keeps_its_receiver() {
    let text = "impl S {\n    fn put(&mut self, key: &str, value: u32) {\n        self.map.insert(key, value);\n    }\n}\nfn main() {\n    s.put(\"a\", 1);\n    S::put(&mut s, \"b\", 2);\n}\n";
    let at = text.find("put").unwrap() + 1;
    let declaration = declaration_at(text, at, Grammar::Rust).unwrap();
    assert_eq!(declaration.receiver.as_deref(), Some("&mut self"));
    let plan = Plan {
        name: "insert".into(),
        parameters: vec![kept(1, "v: u32"), kept(0, "key: &str")],
    };
    assert_eq!(
        change(text, at, Grammar::Rust, &plan),
        "impl S {\n    fn insert(&mut self, v: u32, key: &str) {\n        self.map.insert(key, v);\n    }\n}\nfn main() {\n    s.insert(1, \"a\");\n    S::insert(&mut s, 2, \"b\");\n}\n"
    );
}

#[test]
fn a_rust_shorthand_field_keeps_its_name() {
    let text = "fn point(x: i32) -> P {\n    P { x }\n}\n";
    let plan = Plan {
        name: "point".into(),
        parameters: vec![kept(0, "left: i32")],
    };
    assert_eq!(
        change(text, 4, Grammar::Rust, &plan),
        "fn point(left: i32) -> P {\n    P { x: left }\n}\n"
    );
}

#[test]
fn a_plan_with_a_bad_name_or_twice_the_same_parameter_is_refused() {
    let plan = |name: &str, parameters: Vec<NewParameter>| Plan {
        name: name.into(),
        parameters,
    };
    assert!(check(&plan("f", vec![kept(0, "a"), added("b", "1")])).is_ok());
    assert!(check(&plan("1f", vec![])).is_err());
    assert!(check(&plan("f", vec![kept(0, "a"), added("a: u8", "1")])).is_err());
    assert!(check(&plan("f", vec![added("  ", "")])).is_err());
}

#[test]
fn grammars_follow_the_language_and_the_extension() {
    assert_eq!(Grammar::of("rs", None), Some(Grammar::Rust));
    assert_eq!(
        Grammar::of("ts", Some(Path::new("a/App.tsx"))),
        Some(Grammar::Tsx)
    );
    assert_eq!(
        Grammar::of("ts", Some(Path::new("a.ts"))),
        Some(Grammar::TypeScript)
    );
    assert_eq!(Grammar::of("js", None), Some(Grammar::JavaScript));
    assert_eq!(Grammar::of("java", None), None);
}

#[test]
fn a_new_parameter_without_a_value_gives_its_name_at_calls() {
    assert_eq!(value_at_calls("unit", " 'm' ", Grammar::JavaScript), "'m'");
    assert_eq!(value_at_calls("mut scale: f64", "", Grammar::Rust), "scale");
    assert_eq!(
        value_at_calls("{ a, b }", "", Grammar::TypeScript),
        "undefined"
    );
    assert_eq!(
        value_at_calls("(x, y): (u8, u8)", "", Grammar::Rust),
        "todo!()"
    );
}

#[test]
fn the_names_given_at_calls_are_found_after_the_edits() {
    let text = "function area(w) {}\narea(2);\narea(4);\n";
    let declaration = declaration_at(text, 10, Grammar::JavaScript).unwrap();
    let plan = Plan {
        name: "area".into(),
        parameters: vec![kept(0, "w"), added("unit", "unit")],
    };
    let mut edits = declaration_edits(text, &declaration, &plan);
    for start in [20, 29] {
        edits.extend(usage_edits(text, start..start + 4, &declaration, &plan));
    }
    let after = apply_text_edits(text, &edits).unwrap();
    assert_eq!(
        after,
        "function area(w, unit) {}\narea(2, unit);\narea(4, unit);\n"
    );
    // The declaration names the parameter too: it is left out.
    let ranges = placeholder_ranges(
        &edits,
        std::slice::from_ref(&declaration.list),
        &strings(&["unit"]),
        false,
    );
    let found: Vec<(usize, &str)> = ranges
        .iter()
        .map(|r| (r.start, &after[r.clone()]))
        .collect();
    assert_eq!(found, vec![(34, "unit"), (49, "unit")]);
    // Without leaving it out, it is found as well.
    assert_eq!(
        placeholder_ranges(&edits, &[], &strings(&["unit"]), false).len(),
        3
    );
    assert!(placeholder_ranges(&edits, &[], &strings(&["other"]), false).is_empty());
}
