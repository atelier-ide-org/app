use super::{element_name, import_key, variable_name};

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
fn a_declaration_is_split_from_its_assignment_and_joined_back() {
    assert!(offers(
        "  const |x: number = f(1, 2);\n",
        "ts",
        "  let x: number;\n  x = f(1, 2);\n"
    ));
    assert!(offers(
        "    let mut |total = 0;\n",
        "rs",
        "    let mut total;\n    total = 0;\n"
    ));
    assert!(offers(
        "    final int |n = a + b;\n",
        "java",
        "    final int n;\n    n = a + b;\n"
    ));
    assert!(offers("  let |x;\n\n  x = 3;\n", "js", "  let x = 3;\n"));
    // Two declarators, or the caret in the value: nothing to split.
    assert!(
        !results("let a = 1, |b = 2;\n", "js")
            .iter()
            .any(|r| r.contains("let a;"))
    );
    assert!(
        !results("let a = f(|x);\n", "js")
            .iter()
            .any(|r| r.contains("let a;"))
    );
}

#[test]
fn a_call_goes_into_a_variable() {
    assert!(offers(
        "    getUser(|id);\n",
        "ts",
        "    const user = getUser(id);\n"
    ));
    assert!(offers(
        "    self.read_config(|path);\n",
        "rs",
        "    let config = self.read_config(path);\n"
    ));
    assert!(offers(
        "    list.si|ze();\n",
        "java",
        "    var size = list.size();\n"
    ));
    assert!(
        offers("    compute|()\n", "py", "    value = compute()\n")
            || offers("    compute|()\n", "py", "    compute = compute()\n")
    );
    assert!(
        !results("    println!(\"{}\", |x);\n", "rs")
            .iter()
            .any(|r| r.contains("let "))
    );
    assert!(
        !results("    x = f(|1);\n", "js")
            .iter()
            .any(|r| r.contains("const "))
    );
}

#[test]
fn variable_names_come_from_the_call() {
    assert_eq!(variable_name("getUserName(id)", "js"), "userName");
    assert_eq!(variable_name("a.b.to_string()", "rs"), "string");
    assert_eq!(variable_name("new Foo()", "js"), "foo");
    assert_eq!(variable_name("items.length", "js"), "value");
    assert_eq!(variable_name("new()", "js"), "value");
}

#[test]
fn compound_assignments_go_both_ways() {
    assert!(offers(
        "    count = cou|nt + 1;\n",
        "js",
        "    count += 1;\n"
    ));
    assert!(offers(
        "    self.x = se|lf.x * 2;\n",
        "rs",
        "    self.x *= 2;\n"
    ));
    assert!(offers(
        "    x -|= a - b;\n",
        "java",
        "    x = x - (a - b);\n"
    ));
    assert!(offers("    x +|= 1\n", "py", "    x = x + 1\n"));
    // `x - a - b` is not `x - (a - b)`.
    assert!(
        !results("    x = x -| a - b;\n", "js")
            .iter()
            .any(|r| r.contains("-="))
    );
}

#[test]
fn arrow_functions_become_functions() {
    assert!(offers(
        "const twice = (a) =|> a * 2;\n",
        "js",
        "function twice(a) {\n    return a * 2;\n}\n"
    ));
    assert!(offers(
        "export const load = async (id: string) =|> {\n    return id;\n};\n",
        "ts",
        "export async function load(id: string) {\n    return id;\n}\n"
    ));
    assert!(offers(
        "items.map(x =|> x + 1);\n",
        "js",
        "items.map(function (x) { return x + 1; });\n"
    ));
}

#[test]
fn functions_become_arrow_functions() {
    assert!(offers(
        "func|tion twice(a) {\n    return a * 2;\n}\n",
        "js",
        "const twice = (a) => a * 2;\n"
    ));
    assert!(offers(
        "export async func|tion run(a: number): Promise<void> {\n    go(a);\n}\n",
        "ts",
        "export const run = async (a: number): Promise<void> => {\n    go(a);\n};\n"
    ));
    assert!(offers(
        "items.map(func|tion (x) { return { x }; });\n",
        "js",
        "items.map((x) => ({ x }));\n"
    ));
    // `this` is not the same in an arrow.
    assert!(
        !results("func|tion f() {\n    return this.x;\n}\n", "js")
            .iter()
            .any(|r| r.contains("=>"))
    );
}

#[test]
fn the_body_of_an_arrow_gets_braces_and_loses_them() {
    assert!(offers(
        "f((a) =|> a + 1);\n",
        "js",
        "f((a) => { return a + 1; });\n"
    ));
    assert!(offers(
        "f((a) =|> { return a + 1; });\n",
        "js",
        "f((a) => a + 1);\n"
    ));
    assert!(offers(
        "f(() =|> ({ a: 1 }));\n",
        "js",
        "f(() => { return { a: 1 }; });\n"
    ));
}

#[test]
fn an_index_loop_becomes_a_loop_over_the_elements() {
    assert!(offers(
        "for (let i = 0; i < users.len|gth; i++) {\n    show(users[i]);\n}\n",
        "ts",
        "for (const user of users) {\n    show(user);\n}\n"
    ));
    assert!(offers(
        "for (int i = 0; i < entries.si|ze(); i++) {\n    print(entries.get(i));\n}\n",
        "java",
        "for (var entry : entries) {\n    print(entry);\n}\n"
    ));
    // The index used for something else stays.
    assert!(
        !results(
            "for (let i = 0; i < a.len|gth; i++) {\n    show(i, a[i]);\n}\n",
            "js"
        )
        .iter()
        .any(|r| r.contains(" of "))
    );
    assert_eq!(element_name("this.children"), "element");
    assert_eq!(element_name("countries"), "country");
    assert_eq!(element_name("data"), "element");
}

#[test]
fn await_and_async_are_added() {
    assert!(offers(
        "async function f() {\n    const user = load|User();\n}\n",
        "js",
        "async function f() {\n    const user = await loadUser();\n}\n"
    ));
    assert!(offers(
        "const f = (id) => {\n    return fe|tch(id);\n};\n",
        "ts",
        "const f = async (id) => {\n    return await fetch(id);\n};\n"
    ));
    assert!(offers(
        "class A {\n    static run() {\n        if (x) {\n            sa|ve();\n        }\n    }\n}\n",
        "ts",
        "class A {\n    static async run() {\n        if (x) {\n            await save();\n        }\n    }\n}\n"
    ));
    assert!(offers(
        "export func|tion f() {\n}\n",
        "js",
        "export async function f() {\n}\n"
    ));
}

#[test]
fn rust_values_are_wrapped_and_unwrap_becomes_a_question_mark() {
    assert!(offers(
        "fn f() -> Option<u8> {\n    retu|rn x;\n}\n",
        "rs",
        "fn f() -> Option<u8> {\n    return Some(x);\n}\n"
    ));
    assert!(offers(
        "fn f() -> Result<u8, E> {\n    a +| b\n}\n",
        "rs",
        "fn f() -> Result<u8, E> {\n    Ok(a + b)\n}\n"
    ));
    assert!(offers(
        "    let a = read(p).unw|rap().len();\n",
        "rs",
        "    let a = read(p)?.len();\n"
    ));
    assert!(offers(
        "    let a = read(p).expect(\"a (file)\")|;\n",
        "rs",
        "    let a = read(p)?;\n"
    ));
}

#[test]
fn imports_are_sorted() {
    assert!(offers(
        "use std::io;\nuse crate::a;|\nuse std::fs;\n\nfn main() {}\n",
        "rs",
        "use crate::a;\nuse std::fs;\nuse std::io;\n\nfn main() {}\n"
    ));
    assert!(offers(
        "import { b } from './z';\nimp|ort a from 'react';\n",
        "ts",
        "import a from 'react';\nimport { b } from './z';\n"
    ));
    assert!(offers(
        "from os import path\nimport sys|\n",
        "py",
        "import sys\nfrom os import path\n"
    ));
    // Already in order: nothing to do.
    assert!(
        !results("import a;|\nimport b;\n", "java")
            .iter()
            .any(|r| r == "import a;\nimport b;\n")
    );
    assert_eq!(
        import_key("import static a.B;", "java"),
        Some("~a.B;".into())
    );
    assert_eq!(import_key("const a = 1;", "js"), None);
}

#[test]
fn a_line_is_joined_with_the_next_one() {
    assert!(offers(
        "    call(|\n        a, b);\n",
        "js",
        "    call(a, b);\n"
    ));
    assert!(offers(
        "    let x = a &&|\n        b;\n",
        "rs",
        "    let x = a && b;\n"
    ));
    assert!(offers(
        "    items|\n        .map(f);\n",
        "js",
        "    items.map(f);\n"
    ));
    assert!(
        !results("    go();|\n    stop();\n", "js")
            .iter()
            .any(|r| r.contains("go();stop") || r.contains("go(); stop"))
    );
}
