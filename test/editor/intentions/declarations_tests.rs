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
fn let_becomes_const_when_never_assigned_again() {
    assert!(offers(
        "  le|t total = 0;\n  show(total);\n",
        "js",
        "  const total = 0;\n  show(total);\n"
    ));
    assert!(offers(
        "le|t a: number = f();\n",
        "ts",
        "const a: number = f();\n"
    ));
    assert!(!gives(
        "le|t total = 0;\ntotal += 1;\n",
        "js",
        "const total"
    ));
    assert!(!gives("le|t i = 0;\ni++;\n", "js", "const i"));
    assert!(!gives("le|t a;\n", "js", "const a"));
    // Two declarators.
    assert!(!gives("le|t a = 1, b = 2;\n", "js", "const a"));
}

#[test]
fn rust_gets_the_explicit_type() {
    assert!(offers("    let |n = 42;\n", "rs", "    let n: i32 = 42;\n"));
    assert!(offers(
        "let mut |x = 1.5;\n",
        "rs",
        "let mut x: f64 = 1.5;\n"
    ));
    assert!(offers("let |b = 7u8;\n", "rs", "let b: u8 = 7u8;\n"));
    assert!(offers(
        "let |s = \"hi\";\n",
        "rs",
        "let s: &str = \"hi\";\n"
    ));
    assert!(offers(
        "let |s = \"hi\".to_string();\n",
        "rs",
        "let s: String = \"hi\".to_string();\n"
    ));
    assert!(offers("let |c = 'x';\n", "rs", "let c: char = 'x';\n"));
    assert!(offers(
        "let |ok = false;\n",
        "rs",
        "let ok: bool = false;\n"
    ));
    assert!(!gives("let |v = Vec::new();\n", "rs", "let v:"));
    assert!(!gives("let |n: u8 = 1;\n", "rs", ": i32"));
}

#[test]
fn var_and_the_explicit_type_go_both_ways() {
    assert!(offers("    v|ar n = 10L;\n", "java", "    long n = 10L;\n"));
    assert!(offers(
        "final v|ar list = new ArrayList<String>();\n",
        "java",
        "final ArrayList<String> list = new ArrayList<String>();\n"
    ));
    assert!(offers("v|ar s = \"a\";\n", "cs", "string s = \"a\";\n"));
    assert!(offers("v|ar d = 1.5m;\n", "cs", "decimal d = 1.5m;\n"));
    assert!(!gives("v|ar x = load();\n", "java", "= load();"));
    let method = "class A {\n    void f() {\n        Foo f|oo = new Foo(1);\n    }\n}\n";
    assert!(offers(
        method,
        "java",
        "class A {\n    void f() {\n        var foo = new Foo(1);\n    }\n}\n"
    ));
    // `var` would be a `HashMap`.
    assert!(!gives(
        "void f() {\n    Map<String, Integer> m| = new HashMap<>();\n}\n",
        "java",
        "var m"
    ));
    assert!(offers(
        "void f() {\n    List<String> x| = new List<>();\n}\n",
        "java",
        "void f() {\n    var x = new List<String>();\n}\n"
    ));
    // A field cannot be `var`, and `long n = 1` is not an `int`.
    assert!(!gives(
        "class A {\n    Foo f|oo = new Foo();\n}\n",
        "java",
        "var foo"
    ));
    assert!(!gives("void f() {\n    long n| = 1;\n}\n", "java", "var n"));
}

#[test]
fn an_object_is_destructured() {
    assert!(offers(
        "  const |a = props.a, b = props.size;\n",
        "js",
        "  const { a, size: b } = props;\n"
    ));
    assert!(offers(
        "const |name = this.user.name;\nconst age = this.user.age;\nshow();\n",
        "ts",
        "const { name, age } = this.user;\nshow();\n"
    ));
    assert!(!gives("const |a = props.a, b = other.b;\n", "js", "{ a"));
    assert!(!gives("const |a = f().a;\n", "js", "{ a }"));
}

#[test]
fn shorthand_properties_go_both_ways() {
    assert!(offers(
        "const o = { na|me: name, age: years };\n",
        "js",
        "const o = { name, age: years };\n"
    ));
    assert!(offers(
        "const o = { na|me, age };\n",
        "ts",
        "const o = { name: name, age };\n"
    ));
    assert!(offers("f({ a|, b });\n", "js", "f({ a: a, b });\n"));
    // An import, a block, a destructuring declaration.
    assert!(!gives("import { a|, b } from 'x';\n", "js", "a: a"));
    assert!(!gives("if (x) { a| }\n", "js", "a: a"));
    assert!(!gives("const { a|, b } = o;\n", "js", "a: a"));
}

#[test]
fn kotlin_switches_val_and_var() {
    assert!(offers("    v|al x = 1\n", "kt", "    var x = 1\n"));
    assert!(offers("v|ar x = 1\n", "kt", "val x = 1\n"));
}

#[test]
fn a_swap_through_a_temporary_becomes_a_tuple_assignment() {
    assert!(offers(
        "    t|mp = a\n    a = b\n    b = tmp\n    print(a)\n",
        "py",
        "    a, b = b, a\n    print(a)\n"
    ));
    assert!(offers(
        "f();\nconst |t = x[0];\nx[0] = x[1];\nx[1] = t;\n",
        "js",
        "f();\n[x[0], x[1]] = [x[1], x[0]];\n"
    ));
    // The temporary is read after.
    assert!(!gives(
        "t|mp = a\na = b\nb = tmp\nprint(tmp)\n",
        "py",
        "a, b = b, a"
    ));
    // The statement before has no `;`: `[` would go on it.
    assert!(!gives(
        "f()\nconst |t = a;\na = b;\nb = t;\n",
        "js",
        "[a, b]"
    ));
}

#[test]
fn rust_items_change_their_visibility_and_more() {
    assert!(offers("f|n run() {}\n", "rs", "pub fn run() {}\n"));
    assert!(offers("pub(crate) st|ruct A;\n", "rs", "struct A;\n"));
    assert!(offers(
        "pub struct A {\n    na|me: String,\n}\n",
        "rs",
        "pub struct A {\n    pub name: String,\n}\n"
    ));
    assert!(offers(
        "impl A {\n    pub f|n new() -> Self {\n",
        "rs",
        "impl A {\n    pub const fn new() -> Self {\n"
    ));
    // The items of a trait and of `impl Trait for T`, the variants of an enum, the locals of a
    // function.
    assert!(!gives(
        "impl Display for A {\n    f|n fmt(&self) {}\n}\n",
        "rs",
        "pub fn"
    ));
    assert!(!gives("trait T {\n    f|n f(&self);\n}\n", "rs", "pub fn"));
    assert!(!gives("enum E {\n    A|,\n}\n", "rs", "pub A"));
    assert!(!gives("fn f() {\n    f|n g() {}\n}\n", "rs", "pub fn g"));
    assert!(!gives("const f|n f() {}\n", "rs", "const const"));
}

#[test]
fn rust_types_derive_debug() {
    assert!(offers(
        "    st|ruct Point {\n",
        "rs",
        "    #[derive(Debug)]\n    struct Point {\n"
    ));
    assert!(offers(
        "#[derive(Clone, Copy)]\n#[serde(default)]\npub en|um E {\n",
        "rs",
        "#[derive(Clone, Copy, Debug)]\n#[serde(default)]\npub enum E {\n"
    ));
    assert!(!gives(
        "#[derive(Debug, Clone)]\nst|ruct A;\n",
        "rs",
        "Debug, Clone, Debug"
    ));
    assert!(!gives(
        "#[derive(Debug, Clone)]\nst|ruct A;\n",
        "rs",
        "#[derive(Debug)]\n#"
    ));
}

#[test]
fn java_methods_get_override_and_static() {
    let class =
        "class A extends B {\n    public String to|String() {\n        return \"A\";\n    }\n}\n";
    assert!(offers(
        class,
        "java",
        "class A extends B {\n    @Override\n    public String toString() {\n        return \"A\";\n    }\n}\n"
    ));
    assert!(!gives(
        "class A extends B {\n    @Override\n    public String to|String() {\n        return \"A\";\n    }\n}\n",
        "java",
        "@Override\n    @Override"
    ));
    // No parent: nothing to override; a constructor neither.
    assert!(!gives(
        "class A {\n    void r|un() {\n    }\n}\n",
        "java",
        "@Override"
    ));
    assert!(!gives(
        "class A extends B {\n    public A|() {\n    }\n}\n",
        "java",
        "@Override"
    ));
    let helpers = "class A {\n    private int count;\n\n    private int tw|ice(int x) {\n        return x * 2;\n    }\n\n    int next() {\n        return count + 1;\n    }\n}\n";
    assert!(offers(
        helpers,
        "java",
        "class A {\n    private int count;\n\n    private static int twice(int x) {\n        return x * 2;\n    }\n\n    int next() {\n        return count + 1;\n    }\n}\n"
    ));
    // `log` may be a method of the parent class.
    assert!(!gives(
        "class A extends B {\n    int tw|ice(int x) {\n        log(x);\n        return Math.max(x, 2);\n    }\n}\n",
        "java",
        "static int twice"
    ));
    let uses_field = "class A {\n    private int count;\n\n    int ne|xt() {\n        return count + 1;\n    }\n}\n";
    assert!(!gives(uses_field, "java", "static int next"));
    assert!(!gives(
        "class A {\n    void a() {\n    }\n\n    void b|() {\n        a();\n    }\n}\n",
        "java",
        "static void b"
    ));
}

#[test]
fn python_functions_change_form() {
    assert!(offers(
        "de|f greet(name):\n    print(name)\n",
        "py",
        "def greet(name) -> None:\n    print(name)\n"
    ));
    assert!(!gives("de|f f(x):\n    return x\n", "py", "-> None"));
    assert!(offers(
        "    a|dd = lambda a, b=1: a + b\n",
        "py",
        "    def add(a, b=1):\n        return a + b\n"
    ));
    assert!(offers(
        "    de|f add(a, b):\n        return a + b\n",
        "py",
        "    add = lambda a, b: a + b\n"
    ));
    assert!(offers(
        "de|f now():\n    return time()\n",
        "py",
        "now = lambda: time()\n"
    ));
    assert!(!gives("de|f f(a: int):\n    return a\n", "py", "lambda"));
    assert!(!gives("@cache\nde|f f(a):\n    return a\n", "py", "lambda"));
}

#[test]
fn typescript_functions_get_their_types() {
    assert!(offers(
        "function f|(a) {\n    if (a) {\n        return 1;\n    }\n    return 2;\n}\n",
        "ts",
        "function f(a): number {\n    if (a) {\n        return 1;\n    }\n    return 2;\n}\n"
    ));
    assert!(offers(
        "export async function lo|g(m) {\n    console.log(m);\n}\n",
        "ts",
        "export async function log(m): Promise<void> {\n    console.log(m);\n}\n"
    ));
    assert!(offers(
        "function f|(): number {\n    return 1;\n}\n",
        "ts",
        "function f() {\n    return 1;\n}\n"
    ));
    assert!(!gives(
        "function f|(a) {\n    return a ? 1 : 'x';\n}\n",
        "ts",
        "function f(a):"
    ));
    assert!(offers(
        "function f(a|, b = 1) {\n",
        "ts",
        "function f(a: any, b = 1) {\n"
    ));
    assert!(offers(
        "const g = (x|?) => x;\n",
        "ts",
        "const g = (x?: any) => x;\n"
    ));
    assert!(offers("  run(ta|sk) {\n", "ts", "  run(task: any) {\n"));
    assert!(!gives("foo(a|, b);\n", "ts", ": any"));
    assert!(!gives("function f(a|: string) {\n", "ts", ": any"));
    assert!(!gives("function f(a|) {\n", "js", ": any"));
}

#[test]
fn exports_go_between_named_and_default() {
    assert!(offers(
        "export function ma|in() {}\n",
        "js",
        "export default function main() {}\n"
    ));
    assert!(offers(
        "export default cl|ass App {}\n",
        "ts",
        "export class App {}\n"
    ));
    assert!(!gives(
        "export function a|() {}\nexport default b;\n",
        "js",
        "export default function a"
    ));
    assert!(!gives(
        "export default function |() {}\n",
        "js",
        "export function"
    ));
}

#[test]
fn a_function_property_becomes_a_method() {
    assert!(offers(
        "  sa|ve: function (item) {\n",
        "js",
        "  save(item) {\n"
    ));
    assert!(offers(
        "  load: async function lo|ad() {\n",
        "ts",
        "  async load() {\n"
    ));
    assert!(!gives("  gen: function* |() {\n", "js", "gen()"));
    assert!(!gives("  run: (|) => {\n", "js", "run()"));
}
