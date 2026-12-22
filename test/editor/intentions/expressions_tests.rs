/// The text after each intention offered at the caret (marked `|`).
fn results(code: &str, language: &str) -> Vec<String> {
    let cursor = code.find('|').expect("a caret");
    let text = code.replacen('|', "", 1);
    super::super::intentions(&text, cursor, language)
        .iter()
        .map(|fix| {
            let mut edits = fix.edits.clone();
            edits.sort_by_key(|e| std::cmp::Reverse(e.range.start));
            let mut out = text.clone();
            for edit in edits {
                out.replace_range(edit.range, &edit.new_text);
            }
            out
        })
        .collect()
}

fn offers(code: &str, language: &str, expected: &str) -> bool {
    let all = results(code, language);
    let found = all.iter().any(|r| r == expected);
    if !found {
        eprintln!("{all:#?}");
    }
    found
}

/// Whether an intention gives a text that has `part`.
fn gives(code: &str, language: &str, part: &str) -> bool {
    results(code, language).iter().any(|r| r.contains(part))
}

#[test]
fn a_double_negation_goes() {
    assert!(offers("if (!|!ready) {}\n", "java", "if (ready) {}\n"));
    assert!(offers("let a = !(|!b.c());\n", "rs", "let a = b.c();\n"));
    // `!!` of JavaScript makes a boolean; `a!!` of Kotlin says it is not null.
    assert!(!offers("const a = !|!b;\n", "js", "const a = b;\n"));
    assert!(!gives("val a = b!|!.c\n", "kt", "val a = b.c"));
    // `!(!a || b)` negates more than `a`.
    assert!(!gives("let x = !(|!a || b);\n", "rs", "let x = a || b;"));
}

#[test]
fn a_comparison_with_a_boolean_is_simplified() {
    assert!(offers("if (done =|= true) {\n", "java", "if (done) {\n"));
    assert!(offers("if a.ok() !|= true {\n", "rs", "if !a.ok() {\n"));
    assert!(offers(
        "if (x < y |== false) {\n",
        "java",
        "if (x >= y) {\n"
    ));
    assert!(offers("if (false =|= done) {\n", "java", "if (!done) {\n"));
    // A `Boolean?` of Kotlin or a `bool?` of C# may be null.
    assert!(!gives("if (done =|= true) {\n", "kt", "if (done) {"));
    assert!(!gives("if (done =|= true) {\n", "cs", "if (done) {"));
}

#[test]
fn a_guarded_access_becomes_an_optional_chain() {
    assert!(offers(
        "const n = user &|& user.name;\n",
        "ts",
        "const n = user?.name;\n"
    ));
    assert!(offers(
        "if (a?.b &|& a.b.c()) {}\n",
        "js",
        "if (a?.b?.c()) {}\n"
    ));
    // Another object on the right.
    assert!(!gives("const n = user &|& other.name;\n", "js", "?."));
}

#[test]
fn python_compares_none_with_is() {
    assert!(offers("if a =|= None:\n", "py", "if a is None:\n"));
    assert!(offers("ok = x !|= None\n", "py", "ok = x is not None\n"));
    assert!(!gives("if a =|= 0:\n", "py", " is "));
}

#[test]
fn an_empty_length_check_becomes_a_truth_test() {
    assert!(offers("if len(items) =|= 0:\n", "py", "if not items:\n"));
    assert!(offers("if len(items) |> 0:\n", "py", "if items:\n"));
    assert!(offers(
        "empty = len(a or b) =|= 0\n",
        "py",
        "empty = not (a or b)\n"
    ));
    // `len(a) > 0` is a boolean, `a` is not: only as a whole condition.
    assert!(!offers("x = len(items) |> 0\n", "py", "x = items\n"));
}

#[test]
fn java_equals_is_flipped_or_made_null_safe() {
    let code = "package a;\n\nimport java.util.List;\n\nclass A {\n    boolean f() {\n        return name.equ|als(\"x\");\n    }\n}\n";
    assert!(offers(
        code,
        "java",
        "package a;\n\nimport java.util.List;\n\nclass A {\n    boolean f() {\n        return \"x\".equals(name);\n    }\n}\n"
    ));
    assert!(offers(
        code,
        "java",
        "package a;\n\nimport java.util.List;\nimport java.util.Objects;\n\nclass A {\n    boolean f() {\n        return Objects.equals(name, \"x\");\n    }\n}\n"
    ));
    assert!(offers(
        "import java.util.Objects;\nboolean b = !a.b().equ|als(c + d);\n",
        "java",
        "import java.util.Objects;\nboolean b = !(c + d).equals(a.b());\n"
    ));
    // `null.equals(…)` would throw.
    assert!(!gives(
        "boolean b = a.equ|als(null);\n",
        "java",
        "null.equals"
    ));
}

#[test]
fn redundant_parentheses_are_removed() {
    assert!(offers("const x = |(a + b);\n", "js", "const x = a + b;\n"));
    assert!(offers(
        "return |(user).name;\n",
        "java",
        "return user.name;\n"
    ));
    assert!(offers("if |(a && b) {\n", "rs", "if a && b {\n"));
    assert!(offers("if |(a and b):\n", "py", "if a and b:\n"));
    // A call, a cast, an arrow's parameters, a tuple, a condition in parentheses: they stay.
    assert!(!gives("foo|(a);\n", "js", "fooa"));
    assert!(!gives(
        "String s = |(String) o;\n",
        "java",
        "String s = String o;"
    ));
    assert!(!gives("const f = |(a) => a;\n", "js", "const f = a => a;"));
    assert!(!gives("x = |(a, b)\n", "py", "x = a, b"));
    assert!(!gives("if |(a) {\n", "js", "if a {"));
    assert!(!gives(
        "const y = |(a + b) * c;\n",
        "js",
        "const y = a + b * c;"
    ));
    assert!(!gives(
        "const y = |(await a).b;\n",
        "js",
        "const y = await a.b;"
    ));
}
