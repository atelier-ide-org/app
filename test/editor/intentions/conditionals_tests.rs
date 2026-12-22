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
fn a_ternary_becomes_an_if_and_back() {
    assert!(offers(
        "    return a |> b ? a : b;\n",
        "js",
        "    if (a > b) {\n        return a;\n    } else {\n        return b;\n    }\n"
    ));
    assert!(offers(
        "  const label = ok |? 'yes' : 'no';\n",
        "ts",
        "  let label;\n  if (ok) {\n      label = 'yes';\n  } else {\n      label = 'no';\n  }\n"
    ));
    assert!(offers(
        "this.max = (a > b) |? a : b;\n",
        "java",
        "if (a > b) {\n    this.max = a;\n} else {\n    this.max = b;\n}\n"
    ));
    assert!(offers(
        "    if (a| > b) {\n        return a;\n    } else {\n        return b;\n    }\n",
        "java",
        "    return a > b ? a : b;\n"
    ));
    assert!(offers(
        "if (ok|) {\n    x = 1;\n} else {\n    x = 2;\n}\n",
        "cs",
        "x = ok ? 1 : 2;\n"
    ));
    assert!(offers(
        "if (ok|) {\n    return 1\n} else {\n    return 2\n}\n",
        "kt",
        "return if (ok) 1 else 2\n"
    ));
    // `var` of Java needs its value, `+=` is no assignment of the value.
    assert!(!gives("var x = ok |? 1 : 2;\n", "java", "var x;"));
    assert!(!gives("x += ok |? 1 : 2;\n", "js", "if (ok)"));
    // Different targets: no ternary.
    assert!(!gives(
        "if (ok|) {\n    x = 1;\n} else {\n    y = 2;\n}\n",
        "js",
        " ? "
    ));
    // The optional parameter of TypeScript is no ternary.
    assert!(!gives("function f(a|?: string) {}\n", "ts", "if ("));
}

#[test]
fn a_python_conditional_expression_becomes_an_if_and_back() {
    assert!(offers(
        "    x = a if a |> b else b\n",
        "py",
        "    if a > b:\n        x = a\n    else:\n        x = b\n"
    ));
    assert!(offers(
        "if |ok:\n    return 1\nelse:\n    return 2\n",
        "py",
        "return 1 if ok else 2\n"
    ));
    assert!(!gives("x = [a for a in b if |a]\n", "py", "else:"));
}

#[test]
fn a_ternary_is_inverted() {
    assert!(offers(
        "const x = a |< b ? 1 : 2;\n",
        "js",
        "const x = a >= b ? 2 : 1;\n"
    ));
    assert!(offers(
        "int x = ok |? f(1, 2) : 0;\n",
        "java",
        "int x = !ok ? 0 : f(1, 2);\n"
    ));
}

#[test]
fn a_null_check_becomes_nullish_coalescing_or_elvis() {
    assert!(offers(
        "const n = name !|= null ? name : 'none';\n",
        "ts",
        "const n = name ?? 'none';\n"
    ));
    assert!(offers(
        "var n = name =|= null ? a || b : name;\n",
        "js",
        "var n = name ?? (a || b);\n"
    ));
    assert!(offers(
        "string n = name !|= null ? name : \"\";\n",
        "cs",
        "string n = name ?? \"\";\n"
    ));
    assert!(offers(
        "val n = i|f (name != null) name else \"none\"\n",
        "kt",
        "val n = name ?: \"none\"\n"
    ));
    // `!==` lets `undefined` through, `??` does not.
    assert!(!gives(
        "const n = name !|== null ? name : 'x';\n",
        "js",
        "??"
    ));
    assert!(!gives(
        "const n = name !|= null ? other : 'x';\n",
        "js",
        "??"
    ));
}

#[test]
fn a_chain_of_if_becomes_a_switch() {
    assert!(offers(
        "    i|f (kind === 'a') {\n        one();\n    } else if (kind === 'b' || kind === 'c') {\n        return two();\n    } else {\n        three();\n    }\n",
        "js",
        "    switch (kind) {\n        case 'a':\n            one();\n            break;\n        case 'b':\n        case 'c':\n            return two();\n        default:\n            three();\n            break;\n    }\n"
    ));
    assert!(offers(
        "if (s.equ|als(\"a\")) {\n    a();\n} else if (\"b\".equals(s)) {\n    b();\n}\n",
        "java",
        "switch (s) {\n    case \"a\":\n        a();\n        break;\n    case \"b\":\n        b();\n        break;\n}\n"
    ));
    // `==` of JavaScript converts, `switch` does not; a `break` would leave the switch.
    assert!(!gives(
        "if (k| == 1) {\n    a();\n} else if (k == 2) {\n    b();\n}\n",
        "js",
        "switch"
    ));
    assert!(!gives(
        "if (k| === 1) {\n    break;\n} else if (k === 2) {\n    b();\n}\n",
        "js",
        "switch"
    ));
    // Two values compared: no switch.
    assert!(!gives(
        "if (a| == 1) {\n    x();\n} else if (b == 2) {\n    y();\n}\n",
        "java",
        "switch"
    ));
}

#[test]
fn a_chain_of_if_becomes_a_match_in_rust() {
    assert!(offers(
        "    i|f n == 1 {\n        one();\n    } else if n == 2 || n == 3 {\n        two();\n    } else {\n        other();\n    }\n",
        "rs",
        "    match n {\n        1 => {\n            one();\n        }\n        2 | 3 => {\n            two();\n        }\n        _ => {\n            other();\n        }\n    }\n"
    ));
    assert!(offers(
        "i|f c == Color::Red {\n    a();\n} else if c == Color::Blue {\n    b();\n}\n",
        "rs",
        "match c {\n    Color::Red => {\n        a();\n    }\n    Color::Blue => {\n        b();\n    }\n    _ => {}\n}\n"
    ));
    // A `String` does not match a pattern of `&str`.
    assert!(!gives(
        "i|f s == \"a\" {\n    a();\n} else if s == \"b\" {\n    b();\n}\n",
        "rs",
        "match"
    ));
}

#[test]
fn a_switch_becomes_a_chain_of_if() {
    assert!(offers(
        "    swi|tch (kind) {\n        case 'a':\n        case 'b':\n            one();\n            break;\n        case 'c':\n            return two();\n        default:\n            three();\n    }\n",
        "ts",
        "    if (kind === 'a' || kind === 'b') {\n        one();\n    } else if (kind === 'c') {\n        return two();\n    } else {\n        three();\n    }\n"
    ));
    assert!(offers(
        "swi|tch (s) {\n    case \"x\":\n        x();\n        break;\n    case 2:\n        y();\n        break;\n}\n",
        "java",
        "if (s.equals(\"x\")) {\n    x();\n} else if (s == 2) {\n    y();\n}\n"
    ));
    // A case that goes on into the next one.
    assert!(!gives(
        "swi|tch (k) {\n    case 1:\n        a();\n    case 2:\n        b();\n        break;\n}\n",
        "js",
        "if ("
    ));
}

#[test]
fn an_else_and_a_default_are_added() {
    assert!(offers(
        "    i|f (a) {\n        x();\n    } else if (b) {\n        y();\n    }\n",
        "js",
        "    if (a) {\n        x();\n    } else if (b) {\n        y();\n    } else {\n    }\n"
    ));
    assert!(offers(
        "i|f ok {\n    go();\n}\n",
        "go",
        "if ok {\n    go();\n} else {\n}\n"
    ));
    assert!(offers(
        "if |ok:\n    go()\nstop()\n",
        "py",
        "if ok:\n    go()\nelse:\n    pass\nstop()\n"
    ));
    assert!(!gives(
        "i|f (a) {\n    x();\n} else {\n    y();\n}\n",
        "js",
        "else {\n}"
    ));
    assert!(!gives(
        "if |ok:\n    go()\nelif b:\n    c()\n",
        "py",
        "pass"
    ));
    assert!(offers(
        "    swi|tch (k) {\n        case 1:\n            a();\n            break;\n    }\n",
        "java",
        "    switch (k) {\n        case 1:\n            a();\n            break;\n        default:\n            break;\n    }\n"
    ));
    assert!(offers(
        "swi|tch k {\ncase 1:\n    a()\n}\n",
        "go",
        "switch k {\ncase 1:\n    a()\ndefault:\n}\n"
    ));
    assert!(offers(
        "switch (k) {|\n    case 1 -> a();\n}\n",
        "java",
        "switch (k) {\n    case 1 -> a();\n    default -> {}\n}\n"
    ));
    assert!(!gives(
        "swi|tch (k) {\n    case 1:\n        break;\n    default:\n        break;\n}\n",
        "js",
        "default:\n    default"
    ));
}

#[test]
fn if_let_and_match_go_both_ways() {
    assert!(offers(
        "    if let Some(x) = |find() {\n        use_it(x);\n    } else {\n        none();\n    }\n",
        "rs",
        "    match find() {\n        Some(x) => {\n            use_it(x);\n        }\n        _ => {\n            none();\n        }\n    }\n"
    ));
    assert!(offers(
        "if let Ok(v) = |r {\n    v.go();\n}\n",
        "rs",
        "match r {\n    Ok(v) => {\n        v.go();\n    }\n    _ => {}\n}\n"
    ));
    assert!(offers(
        "    mat|ch find() {\n        Some(x) => {\n            use_it(x);\n        }\n        _ => {\n            none();\n        }\n    }\n",
        "rs",
        "    if let Some(x) = find() {\n        use_it(x);\n    } else {\n        none();\n    }\n"
    ));
    assert!(offers(
        "let n = mat|ch a {\n    Some(x) => x,\n    _ => 0,\n};\n",
        "rs",
        "let n = if let Some(x) = a {\n    x\n} else {\n    0\n};\n"
    ));
    assert!(offers(
        "mat|ch a {\n    Some(x) => go(x),\n    _ => (),\n}\n",
        "rs",
        "if let Some(x) = a {\n    go(x)\n}\n"
    ));
    // Three arms, or a guard: the match stays.
    assert!(!gives(
        "mat|ch a {\n    1 => x(),\n    2 => y(),\n    _ => z(),\n}\n",
        "rs",
        "if let"
    ));
    assert!(!gives(
        "mat|ch a {\n    Some(x) if x > 1 => x,\n    _ => 0,\n}\n",
        "rs",
        "if let"
    ));
}

#[test]
fn is_some_becomes_if_let() {
    assert!(offers(
        "    if self.user.is_so|me() {\n",
        "rs",
        "    if let Some(user) = &self.user {\n"
    ));
    assert!(offers(
        "if load_config().is_o|k() {\n",
        "rs",
        "if let Ok(config) = load_config() {\n"
    ));
    // The block reads the option itself: the value gets another name.
    assert!(offers(
        "if x.is_so|me() {\n    log(x);\n}\n",
        "rs",
        "if let Some(value) = &x {\n    log(x);\n}\n"
    ));
    assert!(!gives("if a.is_some() && b|.is_some() {\n", "rs", "if let"));
}
