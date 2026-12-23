//! What can be run in a file: its tests, the groups they are in, and its `main`. Read with
//! tree-sitter, for the icons of the gutter and to find a test of the results again.

use crate::languages::ItemKind;
use crate::languages::{cpp, csharp, go, java, javascript, kotlin, lexical::Decl, python, rust};
use std::path::Path;
use tree_sitter::Node;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Main,
    Test,
    /// A module, a class or a `describe` with tests in it.
    Suite,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Target {
    /// 0-based.
    pub line: usize,
    pub kind: Kind,
    /// Its name after those of the groups around it, in the file.
    pub path: Vec<String>,
    /// Runs as several tests, whose names are only known then (`it.each`, `rstest`,
    /// `@ParameterizedTest`).
    pub many: bool,
}

impl Target {
    pub fn name(&self) -> &str {
        self.path.last().map_or("", String::as_str)
    }
}

/// The tests and the `main` of a file, in the order of the text. `language` as
/// `project::language` names it.
pub fn find(path: &Path, language: &str, text: &str) -> Vec<Target> {
    let mut out = Vec::new();
    match language {
        "rs" if text.contains("#[") || text.contains("fn main") => {
            if let Some(tree) = rust::analysis::parse(text) {
                rust_items(tree.root_node(), text, &mut Vec::new(), &mut out);
                if !rust_program(path) {
                    out.retain(|t| t.kind != Kind::Main);
                }
            }
        }
        "js" | "ts" if is_js_test(path, text) => {
            let dialect = javascript::analysis::Dialect::of(Some(path), language);
            let _dialect = javascript::analysis::use_dialect(dialect);
            if let Some(tree) = javascript::analysis::parse_tree(text) {
                js_calls(tree.root_node(), text, &mut Vec::new(), &mut out);
            }
        }
        "py" if text.contains("test") || text.contains("__main__") => {
            if let Some(tree) = python::analysis::parse(text) {
                python_items(tree.root_node(), path, text, &mut out);
            }
        }
        "go" if text.contains("func ") => {
            if let Some(tree) = go::analysis::parse(text) {
                go_items(tree.root_node(), path, text, &mut out);
            }
        }
        "java" if text.contains('@') || text.contains("main") => {
            if let Some(tree) = java::analysis::parse(text) {
                java_classes(tree.root_node(), text, &mut Vec::new(), &mut out);
            }
        }
        "kt" if text.contains('@') || text.contains("main") => {
            let decls = kotlin::analysis::declarations(text);
            declared(&decls, text, &mut out, |d| {
                if d.name == "main" && d.parents.is_empty() && d.kind == ItemKind::Function {
                    return Some((Kind::Main, false));
                }
                let many = d
                    .annotations
                    .iter()
                    .filter_map(|a| kotlin::analysis::test_annotation(a))
                    .reduce(|a, b| a | b)?;
                (d.kind == ItemKind::Method).then_some((Kind::Test, many))
            });
        }
        "cs" => {
            let decls = csharp::analysis::declarations(text);
            declared(&decls, text, &mut out, |d| {
                let many = d
                    .annotations
                    .iter()
                    .filter_map(|a| csharp::analysis::test_attribute(a))
                    .reduce(|a, b| a | b);
                match many {
                    Some(many) if d.kind == ItemKind::Method => Some((Kind::Test, many)),
                    None if d.name == "Main"
                        && d.kind == ItemKind::Method
                        && d.modifiers.iter().any(|m| m == "static") =>
                    {
                        Some((Kind::Main, false))
                    }
                    _ => None,
                }
            });
            if !out.iter().any(|t| t.kind == Kind::Main)
                && let Some(line) = csharp::analysis::top_level_statement(text)
            {
                out.insert(
                    0,
                    Target {
                        line,
                        kind: Kind::Main,
                        path: vec!["Main".into()],
                        many: false,
                    },
                );
                out.sort_by_key(|t| t.line);
            }
        }
        "c" | "cpp" if text.contains("main") || text.contains("TEST") => cpp_items(text, &mut out),
        _ => {}
    }
    out
}

// ---- C and C++ ---------------------------------------------------------------------------

/// A test of GoogleTest declared on a line (`TEST(Suite, Name)`, `TEST_F`, `TEST_P`,
/// `TYPED_TEST`): its suite, its name, and whether it runs as several.
pub fn gtest_test(line: &str) -> Option<(String, String, bool)> {
    let (call, rest) = line.trim_start().split_once('(')?;
    let many = match call.trim_end() {
        "TEST" | "TEST_F" => false,
        "TEST_P" | "TYPED_TEST" | "TYPED_TEST_P" => true,
        _ => return None,
    };
    let (suite, name) = rest.split(')').next()?.split_once(',')?;
    let word = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || c == '_');
    let (suite, name) = (suite.trim(), name.trim());
    (word(suite) && word(name)).then(|| (suite.to_string(), name.to_string(), many))
}

/// The `main` of a C or C++ file, and its tests of GoogleTest.
fn cpp_items(text: &str, out: &mut Vec<Target>) {
    if text.contains("main")
        && let Some(tree) = cpp::analysis::parse(text)
    {
        for node in children(tree.root_node()) {
            if node.kind() == "function_definition"
                && let Some(declarator) = node.child_by_field_name("declarator")
                && cpp::analysis::declared_name(declarator)
                    .is_some_and(|n| slice(n, text) == "main")
            {
                out.push(Target {
                    line: node.start_position().row,
                    kind: Kind::Main,
                    path: vec!["main".into()],
                    many: false,
                });
            }
        }
    }
    for (line, content) in text.lines().enumerate() {
        if let Some((suite, name, many)) = gtest_test(content) {
            out.push(Target {
                line,
                kind: Kind::Test,
                path: vec![suite, name],
                many,
            });
        }
    }
    out.sort_by_key(|t| t.line);
}

// ---- Kotlin and C# -----------------------------------------------------------------------

/// The tests and the `main` of the declarations of a file read without a parser: `kind` says
/// what a declaration is. A class with tests is their group.
fn declared(
    decls: &[Decl],
    text: &str,
    out: &mut Vec<Target>,
    kind: impl Fn(&Decl) -> Option<(Kind, bool)>,
) {
    let line = |d: &Decl| crate::languages::lsp::to_position(text, d.range.start).0;
    let mut found: Vec<Target> = Vec::new();
    for decl in decls {
        if let Some((kind, many)) = kind(decl) {
            let mut path = decl.parents.clone();
            path.push(decl.name.clone());
            found.push(Target {
                line: line(decl),
                kind,
                path,
                many,
            });
        }
    }
    // The classes, before their tests.
    for decl in decls.iter().filter(|d| {
        matches!(
            d.kind,
            ItemKind::Class | ItemKind::Interface | ItemKind::Enum
        )
    }) {
        let mut path = decl.parents.clone();
        path.push(decl.name.clone());
        let has_tests = found.iter().any(|t| {
            t.kind == Kind::Test && t.path.len() > path.len() && t.path.starts_with(&path)
        });
        if has_tests {
            found.push(Target {
                line: line(decl),
                kind: Kind::Suite,
                path,
                many: false,
            });
        }
    }
    found.sort_by_key(|t| (t.line, t.kind != Kind::Suite));
    out.extend(found);
}

fn slice<'a>(node: Node, text: &'a str) -> &'a str {
    &text[node.byte_range()]
}

fn children(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).collect()
}

/// Adds a group before its tests, when it has some.
fn group(out: &mut Vec<Target>, at: usize, line: usize, path: &[String], many: bool) {
    if out[at..].iter().any(|t| t.kind != Kind::Main) {
        out.insert(
            at,
            Target {
                line,
                kind: Kind::Suite,
                path: path.to_vec(),
                many,
            },
        );
    }
}

// ---- Go ----------------------------------------------------------------------------------

/// What `go test` runs of a function of a `_test.go` file: `TestX`, `BenchmarkX`, `ExampleX`,
/// `FuzzX`, whose next letter is not a lower-case one (`Testing` is not a test).
pub fn go_test_kind(name: &str) -> Option<&'static str> {
    ["Test", "Benchmark", "Example", "Fuzz"]
        .into_iter()
        .find(|prefix| {
            name.strip_prefix(prefix)
                .is_some_and(|rest| !rest.starts_with(|c: char| c.is_lowercase()))
        })
}

fn go_items(root: Node, path: &Path, text: &str, out: &mut Vec<Target>) {
    let test_file = path
        .file_name()
        .is_some_and(|n| n.to_string_lossy().ends_with("_test.go"));
    let main_package = children(root).into_iter().any(|n| {
        n.kind() == "package_clause"
            && children(n)
                .first()
                .is_some_and(|name| slice(*name, text) == "main")
    });
    for node in children(root) {
        if node.kind() != "function_declaration" {
            continue;
        }
        let Some(name) = node.child_by_field_name("name").map(|n| slice(n, text)) else {
            continue;
        };
        let line = node.start_position().row;
        if test_file && go_test_kind(name).is_some() {
            // `t.Run` makes subtests whose names are only known when they run.
            let many = node
                .child_by_field_name("body")
                .is_some_and(|b| slice(b, text).contains(".Run("));
            out.push(Target {
                line,
                kind: Kind::Test,
                path: vec![name.to_string()],
                many,
            });
        } else if !test_file && main_package && name == "main" {
            out.push(Target {
                line,
                kind: Kind::Main,
                path: vec!["main".into()],
                many: false,
            });
        }
    }
}

// ---- Rust --------------------------------------------------------------------------------

/// The file is the root of a program: elsewhere `fn main` is a function as another.
fn rust_program(path: &Path) -> bool {
    path.file_name().is_some_and(|n| n == "main.rs")
        || path
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|n| n == "bin" || n == "examples")
}

/// Whether an attribute makes a test of a function, and whether it makes several.
fn rust_test(attribute: &str) -> Option<bool> {
    let inner = attribute
        .trim_start_matches("#[")
        .trim_end_matches(']')
        .trim();
    let name = inner.split(['(', '=']).next().unwrap_or("").trim();
    match name.rsplit("::").next().unwrap_or("").trim() {
        "test" => Some(false),
        "rstest" | "test_case" | "case" | "apply" => Some(true),
        _ => None,
    }
}

fn rust_items(parent: Node, text: &str, path: &mut Vec<String>, out: &mut Vec<Target>) {
    let mut test: Option<bool> = None;
    for node in children(parent) {
        match node.kind() {
            "attribute_item" => {
                if let Some(many) = rust_test(slice(node, text)) {
                    test = Some(test.unwrap_or(false) | many);
                }
                continue;
            }
            "line_comment" | "block_comment" => continue,
            "mod_item" => {
                if let (Some(name), Some(body)) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("body"),
                ) {
                    path.push(slice(name, text).to_string());
                    let at = out.len();
                    rust_items(body, text, path, out);
                    group(out, at, node.start_position().row, path, false);
                    path.pop();
                }
            }
            "function_item" => {
                if let Some(name) = node.child_by_field_name("name") {
                    let name = slice(name, text);
                    let kind = match test {
                        Some(_) => Some(Kind::Test),
                        None if name == "main" && path.is_empty() => Some(Kind::Main),
                        None => None,
                    };
                    if let Some(kind) = kind {
                        let mut full = path.clone();
                        full.push(name.to_string());
                        out.push(Target {
                            line: node.start_position().row,
                            kind,
                            path: full,
                            many: test == Some(true),
                        });
                    }
                }
            }
            _ => {}
        }
        test = None;
    }
}

// ---- JavaScript and TypeScript -----------------------------------------------------------

/// Whether a file holds tests, from its name or from the runner it imports: `test(…)` is an
/// ordinary call anywhere else.
fn is_js_test(path: &Path, text: &str) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name.contains(".test.")
        || name.contains(".spec.")
        || name.contains("_test.")
        || path.components().any(|c| c.as_os_str() == "__tests__")
        || ["vitest", "@jest/globals", "node:test", "bun:test"]
            .iter()
            .any(|m| text.contains(&format!("'{m}'")) || text.contains(&format!("\"{m}\"")))
}

/// What a call of a test runner declares: `it.only`, `describe.each(…)`, `test.skip`.
fn js_callee(node: Node, text: &str) -> Option<(Kind, bool)> {
    match node.kind() {
        "identifier" => match slice(node, text) {
            "it" | "test" | "specify" => Some((Kind::Test, false)),
            "describe" | "suite" | "context" => Some((Kind::Suite, false)),
            _ => None,
        },
        "member_expression" => {
            let (kind, many) = js_callee(node.child_by_field_name("object")?, text)?;
            match slice(node.child_by_field_name("property")?, text) {
                "only" | "skip" | "concurrent" | "sequential" | "failing" | "fails" | "skipIf"
                | "runIf" | "if" => Some((kind, many)),
                "each" | "for" => Some((kind, true)),
                // `test.describe`, as Playwright has it; `test.beforeEach` is no test.
                "describe" => Some((Kind::Suite, many)),
                _ => None,
            }
        }
        // `it.each([…])('…')`, and the same with a table in a template string.
        "call_expression" => js_callee(node.child_by_field_name("function")?, text)
            .filter(|_| !matches!(node.child_by_field_name("function"), Some(f) if f.kind() == "identifier")),
        _ => None,
    }
}

/// A title as the runner will show it, and whether a part of it is only known when it runs.
fn js_title(node: Node, text: &str) -> Option<(String, bool)> {
    match node.kind() {
        "string" | "template_string" => {
            let raw = slice(node, text);
            let raw = raw.get(1..raw.len().saturating_sub(1))?;
            let open = node.kind() == "template_string" && raw.contains("${");
            Some((unescape(raw), open))
        }
        // `describe(Parser, …)`: the runner takes the name of the class.
        "identifier" => Some((slice(node, text).to_string(), false)),
        _ => None,
    }
}

fn unescape(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            },
            c => out.push(c),
        }
    }
    out
}

fn js_calls(node: Node, text: &str, path: &mut Vec<String>, out: &mut Vec<Target>) {
    if node.kind() == "call_expression"
        && let Some((kind, many)) = node
            .child_by_field_name("function")
            .and_then(|f| js_callee(f, text))
        && let Some(arguments) = node.child_by_field_name("arguments")
    {
        let arguments = children(arguments);
        // `it.each([1, 2])` alone is not the test yet: its title comes with the next call.
        if arguments.len() > 1
            && let Some((title, open)) = js_title(arguments[0], text)
        {
            let line = node.start_position().row;
            path.push(title);
            let many = many || open;
            if kind == Kind::Suite {
                let at = out.len();
                for argument in &arguments[1..] {
                    js_calls(*argument, text, path, out);
                }
                group(out, at, line, path, many);
            } else {
                out.push(Target {
                    line,
                    kind,
                    path: path.clone(),
                    many,
                });
            }
            path.pop();
            return;
        }
    }
    for child in children(node) {
        js_calls(child, text, path, out);
    }
}

// ---- Python ------------------------------------------------------------------------------

fn python_items(root: Node, path: &Path, text: &str, out: &mut Vec<Target>) {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    // The files pytest collects; a `test_…` function elsewhere may be anything.
    let test_file = stem.starts_with("test_") || stem.ends_with("_test") || stem == "tests";
    for node in children(root) {
        let item = definition(node);
        let Some(name) = item
            .child_by_field_name("name")
            .map(|n| slice(n, text).to_string())
        else {
            if node.kind() == "if_statement"
                && node.child_by_field_name("condition").is_some_and(|c| {
                    let condition = slice(c, text);
                    condition.contains("__name__") && condition.contains("__main__")
                })
            {
                out.push(Target {
                    line: node.start_position().row,
                    kind: Kind::Main,
                    path: vec!["__main__".into()],
                    many: false,
                });
            }
            continue;
        };
        let line = item.start_position().row;
        if item.kind() == "function_definition" && test_file && name.starts_with("test") {
            out.push(Target {
                line,
                kind: Kind::Test,
                path: vec![name],
                many: false,
            });
        } else if item.kind() == "class_definition" {
            let unittest = item
                .child_by_field_name("superclasses")
                .is_some_and(|s| slice(s, text).contains("TestCase"));
            if unittest || (test_file && name.starts_with("Test")) {
                let at = out.len();
                let body = item.child_by_field_name("body").map(children);
                for method in body.unwrap_or_default().into_iter().map(definition) {
                    if method.kind() == "function_definition"
                        && let Some(n) = method.child_by_field_name("name")
                        && slice(n, text).starts_with("test")
                    {
                        out.push(Target {
                            line: method.start_position().row,
                            kind: Kind::Test,
                            path: vec![name.clone(), slice(n, text).to_string()],
                            many: false,
                        });
                    }
                }
                group(out, at, line, &[name], false);
            }
        }
    }
}

/// The function or the class under its decorators.
fn definition(node: Node) -> Node {
    node.child_by_field_name("definition")
        .filter(|_| node.kind() == "decorated_definition")
        .unwrap_or(node)
}

// ---- Java --------------------------------------------------------------------------------

/// The package a Java file declares; empty without one.
pub fn java_package(text: &str) -> String {
    text.lines()
        .find_map(|l| l.trim().strip_prefix("package "))
        .and_then(|l| l.split(';').next())
        .map(|p| p.trim().to_string())
        .unwrap_or_default()
}

fn java_classes(parent: Node, text: &str, path: &mut Vec<String>, out: &mut Vec<Target>) {
    for node in children(parent) {
        if !matches!(node.kind(), "class_declaration" | "record_declaration") {
            continue;
        }
        let (Some(name), Some(body)) = (
            node.child_by_field_name("name"),
            node.child_by_field_name("body"),
        ) else {
            continue;
        };
        path.push(slice(name, text).to_string());
        let at = out.len();
        for member in children(body) {
            if member.kind() != "method_declaration" {
                continue;
            }
            let Some(method) = member.child_by_field_name("name") else {
                continue;
            };
            let modifiers = children(member)
                .into_iter()
                .find(|c| c.kind() == "modifiers");
            let annotations: Vec<&str> = modifiers
                .map(children)
                .unwrap_or_default()
                .into_iter()
                .filter_map(|a| a.child_by_field_name("name"))
                .map(|n| slice(n, text).rsplit('.').next().unwrap_or(""))
                .collect();
            let many = annotations.iter().any(|a| {
                matches!(
                    *a,
                    "ParameterizedTest" | "RepeatedTest" | "TestFactory" | "TestTemplate"
                )
            });
            let mut full = path.clone();
            full.push(slice(method, text).to_string());
            let kind = if many || annotations.contains(&"Test") {
                Kind::Test
            } else if slice(method, text) == "main"
                && modifiers.is_some_and(|m| slice(m, text).contains("static"))
            {
                Kind::Main
            } else {
                continue;
            };
            out.push(Target {
                line: method.start_position().row,
                kind,
                path: full,
                many,
            });
        }
        java_classes(body, text, path, out);
        // The line of the name: the declaration starts at its annotations.
        group(out, at, name.start_position().row, path, false);
        path.pop();
    }
}

#[cfg(test)]
#[path = "../../../test/features/testing/targets_tests.rs"]
mod tests;
