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

#[test]
fn the_operands_of_a_comparison_are_flipped() {
    assert!(offers("if (a =|= b) {}\n", "js", "if (b == a) {}\n"));
    assert!(offers(
        "if (x + 1 <|= y) {}\n",
        "java",
        "if (y >= x + 1) {}\n"
    ));
    assert!(offers(
        "let ok = a &|& b || c;\n",
        "rs",
        "let ok = b && a || c;\n"
    ));
    assert!(offers("if a |and b:\n", "py", "if b and a:\n"));
    // `<` of a generic type is no comparison.
    assert!(
        !results("let v: Vec<|u8> = x;\n", "rs")
            .iter()
            .any(|r| r.contains("u8 >"))
    );
}

#[test]
fn de_morgan_goes_both_ways() {
    assert!(offers(
        "if (a &|& b == c) {}\n",
        "js",
        "if (!(!a || b != c)) {}\n"
    ));
    assert!(offers("if (!(a |&& b)) {}\n", "js", "if (!a || !b) {}\n"));
    assert!(offers(
        "let x = y && !(a ||| b);\n",
        "rs",
        "let x = y && (!a && !b);\n"
    ));
}

#[test]
fn an_if_is_inverted() {
    assert!(offers(
        "    if (a| > 1) {\n        x();\n    } else {\n        y();\n    }\n",
        "js",
        "    if (a <= 1) {\n        y();\n    } else {\n        x();\n    }\n"
    ));
    assert!(offers(
        "if ready| {\n    go();\n}\nelse {\n    wait();\n}\n",
        "rs",
        "if !ready {\n    wait();\n}\nelse {\n    go();\n}\n"
    ));
    assert!(
        offers(
            "if a:\n    x()\nel|se:\n    y()\n",
            "py",
            "if a:\n    x()\nelse:\n    y()\n"
        ) || offers(
            "if |a:\n    x()\nelse:\n    y()\n",
            "py",
            "if not a:\n    y()\nelse:\n    x()\n"
        )
    );
    // Without an `else`, nothing to swap.
    assert!(
        !results("if (a|) {\n    x();\n}\n", "js")
            .iter()
            .any(|r| r.contains("!a"))
    );
}

#[test]
fn nested_ifs_are_merged_and_split() {
    let nested = "    if (a|) {\n        if (b || c) {\n            go();\n        }\n    }\n";
    let merged = "    if (a && (b || c)) {\n        go();\n    }\n";
    assert!(offers(nested, "js", merged));
    assert!(offers(
        "    if (a &|& b) {\n        go();\n    }\n",
        "java",
        "    if (a) {\n        if (b) {\n            go();\n        }\n    }\n"
    ));
    assert!(offers(
        "if a| {\n    if b {\n        go();\n    }\n}\n",
        "rs",
        "if a && b {\n    go();\n}\n"
    ));
    assert!(offers(
        "if a|:\n    if b:\n        go()\n",
        "py",
        "if a and b:\n    go()\n"
    ));
    assert!(offers(
        "if a a|nd b:\n    go()\n",
        "py",
        "if a:\n    if b:\n        go()\n"
    ));
    // Something else in the outer `if`: they stay.
    let busy = "if (a|) {\n    if (b) {\n        go();\n    }\n    stop();\n}\n";
    assert!(!results(busy, "js").iter().any(|r| r.contains("a && b")));
}

#[test]
fn else_and_if_are_merged() {
    assert!(offers(
        "if (a) {\n    x();\n} el|se {\n    if (b) {\n        y();\n    } else {\n        z();\n    }\n}\n",
        "js",
        "if (a) {\n    x();\n} else if (b) {\n    y();\n} else {\n    z();\n}\n"
    ));
}

#[test]
fn the_condition_is_returned() {
    assert!(offers(
        "    if (a| == b) {\n        return true;\n    } else {\n        return false;\n    }\n",
        "java",
        "    return a == b;\n"
    ));
    assert!(offers(
        "    if (a| < b) {\n        return false;\n    }\n    return true;\n",
        "ts",
        "    return a >= b;\n"
    ));
    assert!(offers(
        "    if ok| {\n        true\n    } else {\n        false\n    }\n",
        "rs",
        "    ok\n"
    ));
    assert!(offers(
        "    if |x:\n        return True\n    return False\n",
        "py",
        "    return x\n"
    ));
}

#[test]
fn an_else_after_a_return_is_removed() {
    assert!(offers(
        "    if (a|) {\n        return 1;\n    } else {\n        x();\n        y();\n    }\n",
        "js",
        "    if (a) {\n        return 1;\n    }\n    x();\n    y();\n"
    ));
    assert!(
        !results("if (a|) {\n    go();\n} else {\n    x();\n}\n", "js")
            .iter()
            .any(|r| r == "if (a) {\n    go();\n}\nx();\n")
    );
}

#[test]
fn kotlin_csharp_go_and_c_share_the_intentions_on_conditions() {
    assert!(offers(
        "if a| > 1 {\n    x()\n} else {\n    y()\n}\n",
        "go",
        "if a <= 1 {\n    y()\n} else {\n    x()\n}\n"
    ));
    assert!(offers(
        "if (ready|) {\n    go()\n} else {\n    wait()\n}\n",
        "kt",
        "if (!ready) {\n    wait()\n} else {\n    go()\n}\n"
    ));
    assert!(offers("if (a &|& b) {}\n", "cs", "if (!(!a || !b)) {}\n"));
    assert!(offers(
        "if (a|) {\n    if (b) {\n        go();\n    }\n}\n",
        "cpp",
        "if (a && b) {\n    go();\n}\n"
    ));
    assert!(offers("if (x <|= y) {}\n", "c", "if (y >= x) {}\n"));
}
