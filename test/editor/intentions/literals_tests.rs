use super::{parse_integer, to_f_string, to_format, to_template};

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

fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(|p| p.to_string()).collect()
}

#[test]
fn a_concatenation_becomes_a_template_literal() {
    assert!(offers(
        "const s = \"Hello \" + na|me + '!';\n",
        "ts",
        "const s = `Hello ${name}!`;\n"
    ));
    assert!(offers(
        "f(\"it's \" +| x.y(1));\n",
        "js",
        "f(`it's ${x.y(1)}`);\n"
    ));
    // Numbers before the first string are added first.
    assert_eq!(to_template(&strings(&["a", "b", "\"=\""])), "`${a + b}=`");
    assert_eq!(to_template(&strings(&["'`${x}'", "y"])), "`\\`\\${x}${y}`");
    // No string: an addition stays.
    assert!(
        !results("const n = a +| b;\n", "js")
            .iter()
            .any(|r| r.contains('`'))
    );
}

#[test]
fn a_rust_concatenation_becomes_format() {
    assert!(offers(
        "let s = \"a{\".to_string() +| &name + \"-\" + &x.len().to_string();\n",
        "rs",
        "let s = format!(\"a{{{name}-{}\", x.len());\n"
    ));
    assert_eq!(to_format(&strings(&["a", "b"])), None);
}

#[test]
fn python_strings_become_f_strings() {
    assert!(offers(
        "msg = \"n=\" + str(n|) + \" ok\"\n",
        "py",
        "msg = f\"n={n} ok\"\n"
    ));
    assert!(offers(
        "msg = '{} is {x:>3}'.for|mat(a, x=b)\n",
        "py",
        "msg = f'{a} is {b:>3}'\n"
    ));
    assert!(offers(
        "msg = \"{0}{0}\".for|mat(k)\n",
        "py",
        "msg = f\"{k}{k}\"\n"
    ));
    assert_eq!(
        to_f_string(&strings(&["'a'", "d[\"k\"]"])),
        Some("f'a{d[\"k\"]}'".into())
    );
    assert_eq!(to_f_string(&strings(&["\"a\"", "d[\"k\"]"])), None);
    assert_eq!(to_f_string(&strings(&["r\"a\"", "x"])), None);
}

#[test]
fn format_arguments_go_into_the_string() {
    assert!(offers(
        "    println!(\"{} has {:?} and {}\", name, items, a.len()|);\n",
        "rs",
        "    println!(\"{name} has {items:?} and {}\", a.len());\n"
    ));
    assert!(offers(
        "    writeln!(f, \"{}\"|, x)?;\n",
        "rs",
        "    writeln!(f, \"{x}\")?;\n"
    ));
    // Already named: nothing to do.
    assert!(
        !results("    println!(\"{x}\"|);\n", "rs")
            .iter()
            .any(|r| r.contains("println!(\"{x}\")") && r != "    println!(\"{x}\");\n")
    );
}

#[test]
fn raw_strings_go_both_ways() {
    assert!(offers(
        "let p = \"C:\\\\d|ir\";\n",
        "rs",
        "let p = r\"C:\\dir\";\n"
    ));
    assert!(offers(
        "let p = r\"C:\\d|ir\";\n",
        "rs",
        "let p = \"C:\\\\dir\";\n"
    ));
    assert!(offers("p = 'a\\\\|b'\n", "py", "p = r'a\\b'\n"));
    // Another escape: a raw string would say something else.
    assert!(
        !results("let p = \"a\\\\b\\n|\";\n", "rs")
            .iter()
            .any(|r| r.contains("r\""))
    );
}

#[test]
fn numbers_change_base() {
    assert!(offers("let x = 25|5;\n", "js", "let x = 0xFF;\n"));
    assert!(offers("let x = 25|5;\n", "js", "let x = 0b11111111;\n"));
    assert!(offers("let x = 25|5;\n", "py", "let x = 0o377;\n"));
    assert!(offers("long x = 0xF|FL;\n", "java", "long x = 255L;\n"));
    assert!(offers(
        "let x = 1_0|24_u32;\n",
        "rs",
        "let x = 0x400_u32;\n"
    ));
    assert!(offers("let x = 0b1|010;\n", "rs", "let x = 10;\n"));
    // A decimal number, or an octal one of Java: left alone.
    assert!(
        results("double d = 1.5|;\n", "java")
            .iter()
            .all(|r| !r.contains("0x"))
    );
    assert!(
        results("int o = 01|7;\n", "java")
            .iter()
            .all(|r| !r.contains("0x"))
    );
    assert_eq!(parse_integer("0x1Fu8", "rs"), Some((31, 16, "u8")));
    assert_eq!(parse_integer("10n", "js"), Some((10, 10, "n")));
    assert_eq!(parse_integer("1e3", "js"), None);
}

#[test]
fn the_suffix_of_a_number_changes_case() {
    assert!(offers("long x = 10|l;\n", "java", "long x = 10L;\n"));
    assert!(offers("float f = 1.5|F;\n", "java", "float f = 1.5f;\n"));
    assert!(offers("long x = 0xff|l;\n", "java", "long x = 0xffL;\n"));
    assert!(
        !results("int x = 0x1|d;\n", "java")
            .iter()
            .any(|r| r.contains("0x1D"))
    );
}
