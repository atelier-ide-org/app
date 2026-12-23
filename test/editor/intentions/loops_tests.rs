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
fn for_of_and_for_each_go_both_ways() {
    assert!(offers(
        "  fo|r (const user of users) {\n    show(user);\n  }\n",
        "js",
        "  users.forEach((user) => {\n    show(user);\n  });\n"
    ));
    assert!(offers(
        "  users.forE|ach((user) => {\n    show(user);\n  });\n",
        "ts",
        "  for (const user of users) {\n    show(user);\n  }\n"
    ));
    assert!(offers(
        "items.filter(ok).forEa|ch(function (item) {\n    item = wrap(item);\n    show(item);\n});\n",
        "js",
        "for (let item of items.filter(ok)) {\n    item = wrap(item);\n    show(item);\n}\n"
    ));
    // `break` and `return` mean something else in a function.
    assert!(!gives(
        "fo|r (const u of users) {\n    if (u) break;\n}\n",
        "js",
        "forEach"
    ));
    assert!(!gives(
        "users.forE|ach((u) => {\n    if (u) return;\n});\n",
        "js",
        "for (const"
    ));
    // The index is a second parameter.
    assert!(!gives(
        "users.forE|ach((u, i) => {\n    show(u, i);\n});\n",
        "js",
        "for (const"
    ));
}

#[test]
fn java_loops_over_the_indexes() {
    assert!(offers(
        "void f(String[] names) {\n    fo|r (String name : names) {\n        print(name);\n    }\n}\n",
        "java",
        "void f(String[] names) {\n    for (int i = 0; i < names.length; i++) {\n        String name = names[i];\n        print(name);\n    }\n}\n"
    ));
    assert!(offers(
        "List<Item> items = load();\nfo|r (var item : items) {\n    use(item, i);\n}\n",
        "java",
        "List<Item> items = load();\nfor (int j = 0; j < items.size(); j++) {\n    var item = items.get(j);\n    use(item, i);\n}\n"
    ));
    // A collection of unknown kind.
    assert!(!gives(
        "fo|r (var item : items) {\n    use(item);\n}\n",
        "java",
        "int i"
    ));
}

#[test]
fn the_other_languages_loop_over_the_elements() {
    assert!(offers(
        "fo|r (int i = 0; i < names.Length; i++) {\n    Print(names[i]);\n}\n",
        "cs",
        "foreach (var name in names) {\n    Print(name);\n}\n"
    ));
    assert!(offers(
        "fo|r (size_t i = 0; i < names.size(); i++) {\n    print(names[i]);\n}\n",
        "cpp",
        "for (auto& name : names) {\n    print(name);\n}\n"
    ));
}

#[test]
fn python_uses_enumerate() {
    assert!(offers(
        "fo|r i in range(len(names)):\n    print(i, names[i])\n",
        "py",
        "for i, name in enumerate(names):\n    print(i, name)\n"
    ));
    assert!(offers(
        "fo|r i in range(len(names)):\n    print(names[i])\n",
        "py",
        "for name in names:\n    print(name)\n"
    ));
    // `names[i] = …` writes to the list: it stays, and so does the index.
    assert!(offers(
        "fo|r i in range(len(names)):\n    names[i] = names[i].strip()\n",
        "py",
        "for i, name in enumerate(names):\n    names[i] = name.strip()\n"
    ));
    assert!(!gives(
        "fo|r i in range(len(names)):\n    print(i)\n",
        "py",
        "enumerate"
    ));
}

#[test]
fn kotlin_uses_with_index() {
    assert!(offers(
        "fo|r (i in names.indices) {\n    println(\"$i ${names[i]}\")\n}\n",
        "kt",
        "for ((i, name) in names.withIndex()) {\n    println(\"$i ${name}\")\n}\n"
    ));
    assert!(offers(
        "fo|r (i in 0 until names.size) {\n    println(names[i])\n}\n",
        "kt",
        "for (name in names) {\n    println(name)\n}\n"
    ));
}

#[test]
fn rust_loops_forever_with_loop() {
    assert!(offers(
        "    wh|ile true {\n        tick();\n    }\n",
        "rs",
        "    loop {\n        tick();\n    }\n"
    ));
    assert!(offers("'outer: wh|ile true {\n", "rs", "'outer: loop {\n"));
    assert!(!gives("wh|ile true_enough {\n", "rs", "loop"));
}
