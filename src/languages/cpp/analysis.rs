//! What the IDE knows of a C or C++ file by itself, with tree-sitter: syntax errors, the
//! structure, the occurrences of a name, keywords, snippets and the names of the file for
//! completion, and where a name of the file is declared. clangd knows better and takes over
//! once it runs; this is what answers before, or without it.
//!
//! A file is read with the grammar of C++, which reads most of C as well; the syntax errors
//! of a file are those of the grammar that finds the fewest, so that C code using `new` or
//! `class` as names is not wrong.

use crate::languages::{Completion, CompletionItem, Diagnostic, ItemKind, Location, Symbol};
use std::{collections::HashSet, ops::Range};
use tree_sitter::{Node, Parser, Tree};

pub const MAX_TEXT: usize = 2_000_000;
const MAX_SYMBOLS: usize = 2000;
const FILE: Range<usize> = 0..usize::MAX;

pub fn parse(text: &str) -> Option<Tree> {
    parse_with(text, false)
}

fn parse_with(text: &str, c: bool) -> Option<Tree> {
    if text.len() > MAX_TEXT {
        return None;
    }
    let mut parser = Parser::new();
    let language = if c {
        tree_sitter_c::LANGUAGE.into()
    } else {
        tree_sitter_cpp::LANGUAGE.into()
    };
    parser.set_language(&language).ok()?;
    parser.parse(text, None)
}

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    &src[node.byte_range()]
}

fn flat(node: Node, src: &str) -> String {
    text(node, src)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn named(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).collect()
}

// ---- Syntax errors -----------------------------------------------------------------------

pub fn syntax_errors(src: &str) -> Vec<Diagnostic> {
    const NAMES: &[&str] = &["identifier", "type_identifier", "field_identifier"];
    let errors = |c: bool| {
        parse_with(src, c)
            .map(|tree| crate::languages::syntax::errors(&tree, src, NAMES))
            .unwrap_or_default()
    };
    let cpp = errors(false);
    if cpp.is_empty() {
        return cpp;
    }
    let c = errors(true);
    if c.len() < cpp.len() { c } else { cpp }
}

// ---- Declarators -------------------------------------------------------------------------

/// The name a declarator declares: `*name`, `name[3]`, `name(int)`, `&name`, `A::name`.
pub fn declared_name(declarator: Node) -> Option<Node> {
    let mut node = declarator;
    for _ in 0..16 {
        match node.kind() {
            "identifier"
            | "field_identifier"
            | "type_identifier"
            | "qualified_identifier"
            | "destructor_name"
            | "operator_name"
            | "primitive_type" => return Some(node),
            _ => {
                node = match node.child_by_field_name("declarator") {
                    Some(inner) => inner,
                    // `&name`, `(name)`: the first named child.
                    None => named(node)
                        .into_iter()
                        .find(|n| n.kind() != "type_qualifier")?,
                };
            }
        }
    }
    None
}

/// The function declarator of a declarator, when it declares a function.
fn function_declarator(declarator: Node) -> Option<Node> {
    let mut node = declarator;
    for _ in 0..16 {
        if node.kind() == "function_declarator" {
            return Some(node);
        }
        node = node.child_by_field_name("declarator")?;
    }
    None
}

/// The last word of a qualified name: `A::b` gives `b`.
fn simple_name(name: Node) -> Node {
    let mut node = name;
    while node.kind() == "qualified_identifier" {
        match node.child_by_field_name("name") {
            Some(inner) => node = inner,
            None => break,
        }
    }
    node
}

/// `(int a, char *b) -> int`, with the type before the name as C writes it.
fn signature(function: Node, ty: Option<Node>, src: &str) -> String {
    let params = function
        .child_by_field_name("parameters")
        .map_or_else(|| "()".to_string(), |p| flat(p, src));
    match ty {
        Some(ty) => format!("{params}: {}", flat(ty, src)),
        None => params,
    }
}

// ---- Structure ---------------------------------------------------------------------------

fn push(
    out: &mut Vec<Symbol>,
    name: Node,
    src: &str,
    kind: ItemKind,
    detail: String,
    depth: usize,
) {
    out.push(Symbol {
        name: flat(name, src),
        kind,
        detail,
        range: name.byte_range(),
        depth,
    });
}

pub fn symbols(src: &str) -> Vec<Symbol> {
    let Some(tree) = parse(src) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    collect(tree.root_node(), src, 0, false, &mut out);
    out
}

fn collect(parent: Node, src: &str, depth: usize, in_class: bool, out: &mut Vec<Symbol>) {
    for node in named(parent) {
        if out.len() >= MAX_SYMBOLS {
            return;
        }
        let ty = node.child_by_field_name("type");
        match node.kind() {
            "function_definition" | "declaration" | "field_declaration" => {
                // `struct S { … } s;`: the type first.
                if let Some(ty) = ty
                    && ty.child_by_field_name("body").is_some()
                {
                    collect_type(ty, src, depth, out);
                }
                for declarator in node.children_by_field_name("declarator", &mut node.walk()) {
                    let Some(name) = declared_name(declarator) else {
                        continue;
                    };
                    match function_declarator(declarator) {
                        Some(function) => {
                            let kind = if in_class || name.kind() == "qualified_identifier" {
                                ItemKind::Method
                            } else {
                                ItemKind::Function
                            };
                            push(out, name, src, kind, signature(function, ty, src), depth);
                        }
                        None if node.kind() == "function_definition" => {}
                        None => {
                            let kind = if in_class {
                                ItemKind::Property
                            } else {
                                ItemKind::Variable
                            };
                            let detail = ty.map(|t| flat(t, src)).unwrap_or_default();
                            // Variables of a function are not part of the structure.
                            if in_class || parent.kind() != "compound_statement" {
                                push(out, name, src, kind, detail, depth);
                            }
                        }
                    }
                }
            }
            "struct_specifier" | "class_specifier" | "union_specifier" | "enum_specifier" => {
                collect_type(node, src, depth, out)
            }
            "type_definition" => {
                if let Some(ty) = ty
                    && ty.child_by_field_name("body").is_some()
                {
                    collect_type(ty, src, depth, out);
                }
                for declarator in node.children_by_field_name("declarator", &mut node.walk()) {
                    if let Some(name) = declared_name(declarator) {
                        let detail = ty.map(|t| flat(t, src)).unwrap_or_default();
                        let detail = detail.lines().next().unwrap_or("").to_string();
                        push(out, name, src, ItemKind::Class, short(detail), depth);
                    }
                }
            }
            "alias_declaration" => {
                if let Some(name) = node.child_by_field_name("name") {
                    let detail = ty.map(|t| flat(t, src)).unwrap_or_default();
                    push(out, name, src, ItemKind::Class, short(detail), depth);
                }
            }
            "namespace_definition" => {
                let name = node.child_by_field_name("name");
                match name {
                    Some(name) => {
                        push(out, name, src, ItemKind::Module, "namespace".into(), depth);
                        if let Some(body) = node.child_by_field_name("body") {
                            collect(body, src, depth + 1, false, out);
                        }
                    }
                    None => {
                        if let Some(body) = node.child_by_field_name("body") {
                            collect(body, src, depth, false, out);
                        }
                    }
                }
            }
            "preproc_def" | "preproc_function_def" => {
                if let Some(name) = node.child_by_field_name("name") {
                    let detail = node
                        .child_by_field_name("parameters")
                        .map(|p| flat(p, src))
                        .unwrap_or_else(|| "#define".into());
                    push(out, name, src, ItemKind::Constant, detail, depth);
                }
            }
            "template_declaration"
            | "linkage_specification"
            | "declaration_list"
            | "preproc_if"
            | "preproc_ifdef"
            | "preproc_else"
            | "preproc_elif" => collect(node, src, depth, in_class, out),
            "access_specifier" => {}
            _ => {}
        }
    }
}

fn short(mut detail: String) -> String {
    if detail.len() > 60 {
        let mut end = 57;
        while !detail.is_char_boundary(end) {
            end -= 1;
        }
        detail.truncate(end);
        detail.push('…');
    }
    detail
}

/// A struct, class, union or enum with its members.
fn collect_type(node: Node, src: &str, depth: usize, out: &mut Vec<Symbol>) {
    let body = node.child_by_field_name("body");
    let (kind, detail) = match node.kind() {
        "enum_specifier" => (ItemKind::Enum, "enum"),
        "class_specifier" => (ItemKind::Class, "class"),
        "union_specifier" => (ItemKind::Class, "union"),
        _ => (ItemKind::Class, "struct"),
    };
    let named_type = node.child_by_field_name("name");
    if let Some(name) = named_type {
        push(out, name, src, kind, detail.into(), depth);
    }
    let Some(body) = body else {
        return;
    };
    let inner = depth + usize::from(named_type.is_some());
    if node.kind() == "enum_specifier" {
        for enumerator in named(body) {
            if enumerator.kind() == "enumerator"
                && let Some(name) = enumerator.child_by_field_name("name")
            {
                let value = enumerator
                    .child_by_field_name("value")
                    .map(|v| flat(v, src))
                    .unwrap_or_default();
                push(out, name, src, ItemKind::Constant, value, inner);
            }
        }
    } else {
        collect(body, src, inner, true, out);
    }
}

// ---- Names -------------------------------------------------------------------------------

fn is_name(node: Node) -> bool {
    matches!(
        node.kind(),
        "identifier" | "type_identifier" | "field_identifier" | "namespace_identifier"
    )
}

fn name_at(tree: &Tree, offset: usize) -> Option<Node<'_>> {
    let root = tree.root_node();
    let found = |at: usize| {
        root.named_descendant_for_byte_range(at, at)
            .filter(|n| is_name(*n))
    };
    found(offset).or_else(|| offset.checked_sub(1).and_then(found))
}

fn all_names<'a>(node: Node<'a>, out: &mut Vec<Node<'a>>) {
    if is_name(node) {
        out.push(node);
    }
    for child in named(node) {
        all_names(child, out);
    }
}

fn is_member(node: Node) -> bool {
    node.kind() == "field_identifier"
}

pub fn highlights(src: &str, offset: usize) -> Vec<Range<usize>> {
    let Some(tree) = parse(src) else {
        return Vec::new();
    };
    let Some(node) = name_at(&tree, offset) else {
        return Vec::new();
    };
    let wanted = text(node, src);
    let member = is_member(node);
    let mut names = Vec::new();
    all_names(tree.root_node(), &mut names);
    names
        .into_iter()
        .filter(|n| text(*n, src) == wanted && is_member(*n) == member)
        .map(|n| n.byte_range())
        .collect()
}

struct Declaration {
    name: Range<usize>,
    kind: ItemKind,
    detail: String,
    scope: Range<usize>,
}

fn enclosing_block(node: Node) -> Range<usize> {
    let mut current = node.parent();
    while let Some(n) = current {
        if matches!(
            n.kind(),
            "compound_statement"
                | "function_definition"
                | "for_statement"
                | "for_range_loop"
                | "lambda_expression"
                | "catch_clause"
        ) {
            return n.byte_range();
        }
        current = n.parent();
    }
    FILE
}

/// Whether a node is inside a function, where its names are locals.
fn in_function(node: Node) -> bool {
    let mut current = node.parent();
    while let Some(n) = current {
        if matches!(
            n.kind(),
            "compound_statement" | "parameter_list" | "for_range_loop" | "lambda_expression"
        ) {
            return true;
        }
        if matches!(n.kind(), "field_declaration_list" | "translation_unit") {
            return false;
        }
        current = n.parent();
    }
    false
}

fn declarations(tree: &Tree, src: &str) -> Vec<Declaration> {
    let mut out = Vec::new();
    declare(tree.root_node(), src, &mut out);
    out
}

fn declare(node: Node, src: &str, out: &mut Vec<Declaration>) {
    let ty = node.child_by_field_name("type");
    let type_text = || ty.map(|t| short(flat(t, src))).unwrap_or_default();
    let scope = |n: Node| {
        if in_function(n) {
            enclosing_block(n)
        } else {
            FILE
        }
    };
    match node.kind() {
        "function_definition"
        | "declaration"
        | "field_declaration"
        | "parameter_declaration"
        | "optional_parameter_declaration"
        | "for_range_loop"
        | "type_definition" => {
            for declarator in node.children_by_field_name("declarator", &mut node.walk()) {
                let Some(name) = declared_name(declarator) else {
                    continue;
                };
                let name = simple_name(name);
                let (kind, detail) = match function_declarator(declarator) {
                    Some(function) => (ItemKind::Function, signature(function, ty, src)),
                    None => match node.kind() {
                        "parameter_declaration" | "optional_parameter_declaration" => {
                            (ItemKind::Parameter, type_text())
                        }
                        "field_declaration" => (ItemKind::Property, type_text()),
                        "type_definition" => (ItemKind::Class, String::new()),
                        _ => (ItemKind::Variable, type_text()),
                    },
                };
                let scope = match kind {
                    ItemKind::Function | ItemKind::Property => FILE,
                    _ => scope(name),
                };
                out.push(Declaration {
                    name: name.byte_range(),
                    kind,
                    detail,
                    scope,
                });
            }
        }
        "struct_specifier"
        | "class_specifier"
        | "union_specifier"
        | "enum_specifier"
        | "namespace_definition"
        | "alias_declaration"
        | "enumerator"
        | "preproc_def"
        | "preproc_function_def" => {
            if let Some(name) = node.child_by_field_name("name") {
                let kind = match node.kind() {
                    "enum_specifier" => ItemKind::Enum,
                    "namespace_definition" => ItemKind::Module,
                    "enumerator" | "preproc_def" => ItemKind::Constant,
                    "preproc_function_def" => ItemKind::Function,
                    _ => ItemKind::Class,
                };
                // `struct S x;` names the type without declaring it.
                let declares = !matches!(
                    node.kind(),
                    "struct_specifier" | "class_specifier" | "union_specifier" | "enum_specifier"
                ) || node.child_by_field_name("body").is_some();
                if declares {
                    out.push(Declaration {
                        name: simple_name(name).byte_range(),
                        kind,
                        detail: String::new(),
                        scope: FILE,
                    });
                }
            }
        }
        _ => {}
    }
    for child in named(node) {
        declare(child, src, out);
    }
}

pub fn definition(src: &str, offset: usize) -> Vec<Location> {
    let Some(tree) = parse(src) else {
        return Vec::new();
    };
    let Some(node) = name_at(&tree, offset) else {
        return Vec::new();
    };
    let wanted = text(node, src);
    let at = node.start_byte();
    let member = is_member(node);
    let all = declarations(&tree, src);
    let same: Vec<&Declaration> = all
        .iter()
        .filter(|d| &src[d.name.clone()] == wanted)
        .filter(|d| !member || matches!(d.kind, ItemKind::Property | ItemKind::Function))
        .collect();
    if same.iter().any(|d| d.name == node.byte_range()) {
        return Vec::new();
    }
    let local = same
        .iter()
        .filter(|d| d.scope != FILE && d.scope.contains(&at) && d.name.start < at)
        .max_by_key(|d| d.name.start);
    let chosen: Vec<&&Declaration> = match local {
        Some(d) => vec![d],
        None => same.iter().filter(|d| d.scope == FILE).collect(),
    };
    chosen
        .into_iter()
        .map(|d| Location::in_text(None, src, d.name.clone()))
        .collect()
}

// ---- Completion --------------------------------------------------------------------------

const KEYWORDS: &[&str] = &[
    "auto",
    "bool",
    "break",
    "case",
    "char",
    "class",
    "const",
    "constexpr",
    "continue",
    "default",
    "delete",
    "do",
    "double",
    "else",
    "enum",
    "explicit",
    "extern",
    "false",
    "float",
    "for",
    "friend",
    "goto",
    "if",
    "inline",
    "int",
    "long",
    "namespace",
    "new",
    "noexcept",
    "nullptr",
    "operator",
    "override",
    "private",
    "protected",
    "public",
    "return",
    "short",
    "signed",
    "sizeof",
    "static",
    "static_cast",
    "struct",
    "switch",
    "template",
    "this",
    "true",
    "typedef",
    "typename",
    "union",
    "unsigned",
    "using",
    "virtual",
    "void",
    "volatile",
    "while",
];

const LIBRARY: &[(&str, ItemKind)] = &[
    ("printf", ItemKind::Function),
    ("fprintf", ItemKind::Function),
    ("malloc", ItemKind::Function),
    ("free", ItemKind::Function),
    ("memcpy", ItemKind::Function),
    ("strlen", ItemKind::Function),
    ("NULL", ItemKind::Constant),
    ("size_t", ItemKind::Class),
    ("std", ItemKind::Module),
];

const SNIPPETS: &[(&str, &str, &str)] = &[
    (
        "main",
        "int main(int argc, char *argv[]) {\n    $0\n    return 0;\n}",
        "cpp.snippet.main",
    ),
    (
        "for",
        "for (int i = 0; i < $0; i++) {\n    \n}",
        "cpp.snippet.for",
    ),
    ("if", "if ($0) {\n    \n}", "cpp.snippet.if"),
    ("while", "while ($0) {\n    \n}", "cpp.snippet.while"),
    ("struct", "struct $0 {\n    \n};", "cpp.snippet.struct"),
    (
        "class",
        "class $0 {\npublic:\n    \n};",
        "cpp.snippet.class",
    ),
    ("inc", "#include <$0>", "cpp.snippet.include"),
    ("once", "#pragma once\n$0", "cpp.snippet.once"),
    (
        "guard",
        "#ifndef $0\n#define \n\n#endif",
        "cpp.snippet.guard",
    ),
];

fn expand(template: &str) -> (String, usize) {
    let caret = template.find("$0").unwrap_or(template.len());
    (template.replacen("$0", "", 1), caret)
}

pub fn word_start(text: &str, offset: usize) -> usize {
    let mut from = offset;
    for (i, c) in text[..offset].char_indices().rev() {
        if !(c.is_alphanumeric() || c == '_') {
            break;
        }
        from = i;
    }
    from
}

fn in_comment_or_string(tree: &Tree, offset: usize) -> bool {
    let at = offset.saturating_sub(1);
    let mut node = tree.root_node().descendant_for_byte_range(at, at);
    while let Some(n) = node {
        if matches!(
            n.kind(),
            "comment"
                | "string_literal"
                | "raw_string_literal"
                | "char_literal"
                | "system_lib_string"
        ) {
            return n.start_byte() < offset;
        }
        node = n.parent();
    }
    false
}

/// Keywords, snippets, a few names of the standard library and the names of the file. After
/// `.`, `->` or `::` only the server knows the members: nothing then.
pub fn complete(src: &str, offset: usize, explicit: bool) -> Option<Completion> {
    let offset = offset.min(src.len());
    let from = word_start(src, offset);
    let typed = &src[from..offset];
    let before = &src[..from];
    if before.ends_with('.') || before.ends_with("->") || before.ends_with("::") {
        return None;
    }
    if typed.is_empty() && !explicit {
        return None;
    }
    let tree = parse(src)?;
    if in_comment_or_string(&tree, offset) {
        return None;
    }
    let mut items: Vec<CompletionItem> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut declared = declarations(&tree, src);
    declared.sort_by_key(|d| offset.abs_diff(d.name.start));
    for d in declared {
        let name = &src[d.name.clone()];
        let visible = d.scope.contains(&offset) && (d.scope == FILE || d.name.end <= from);
        if !visible
            || name == typed
            || d.kind == ItemKind::Property
            || !seen.insert(name.to_string())
        {
            continue;
        }
        let mut item = CompletionItem::new(name, d.kind).rank(20);
        if !d.detail.is_empty() {
            item = item.detail(d.detail);
        }
        if d.kind == ItemKind::Function && !src[offset..].starts_with('(') {
            item = item.insert(format!("{name}()"), Some(name.len() + 1));
        }
        items.push(item);
    }
    for (name, kind) in LIBRARY {
        if seen.insert((*name).to_string()) {
            items.push(CompletionItem::new(*name, *kind).rank(40));
        }
    }
    for keyword in KEYWORDS {
        items.push(CompletionItem::new(*keyword, ItemKind::Keyword).rank(60));
    }
    for (trigger, template, key) in SNIPPETS {
        let (body, caret) = expand(template);
        items.push(
            CompletionItem::new(*trigger, ItemKind::Snippet)
                .detail(crate::i18n::t(key))
                .insert(body, Some(caret))
                .rank(70),
        );
    }
    Some(Completion { from, items })
}

#[cfg(test)]
#[path = "../../../test/languages/cpp/analysis/tests.rs"]
mod tests;
