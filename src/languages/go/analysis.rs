//! What the IDE knows of a Go file by itself, with tree-sitter: syntax errors, the structure,
//! the occurrences of a name, keywords, snippets and the names of the file for completion, and
//! where a name of the file is declared. gopls knows better and takes over once it runs; this
//! is what answers before, or without it.

use crate::languages::{Completion, CompletionItem, Diagnostic, ItemKind, Location, Symbol};
use std::{collections::HashSet, ops::Range};
use tree_sitter::{Node, Parser, Tree};

/// Bigger files are left to the server: parsing them on every change would slow typing.
pub const MAX_TEXT: usize = 2_000_000;
const MAX_SYMBOLS: usize = 2000;
/// The scope of a name of the package.
const FILE: Range<usize> = 0..usize::MAX;

pub fn parse(text: &str) -> Option<Tree> {
    if text.len() > MAX_TEXT {
        return None;
    }
    let mut parser = Parser::new();
    parser.set_language(&tree_sitter_go::LANGUAGE.into()).ok()?;
    parser.parse(text, None)
}

fn text<'a>(node: Node, src: &'a str) -> &'a str {
    &src[node.byte_range()]
}

/// The text of a node on one line.
fn flat(node: Node, src: &str) -> String {
    text(node, src)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn named(node: Node) -> Vec<Node> {
    node.named_children(&mut node.walk()).collect()
}

/// The nodes of a field that may be given several times: `a, b int`.
fn all_of<'a>(node: Node<'a>, field: &str) -> Vec<Node<'a>> {
    node.children_by_field_name(field, &mut node.walk())
        .collect()
}

// ---- Syntax errors -----------------------------------------------------------------------

pub fn syntax_errors(src: &str) -> Vec<Diagnostic> {
    match parse(src) {
        Some(tree) => crate::languages::syntax::errors(
            &tree,
            src,
            &["identifier", "type_identifier", "field_identifier"],
        ),
        None => Vec::new(),
    }
}

// ---- Structure ---------------------------------------------------------------------------

/// `(a int, b string) error`.
pub fn signature(node: Node, src: &str) -> String {
    let params = node
        .child_by_field_name("parameters")
        .map_or_else(|| "()".to_string(), |p| flat(p, src));
    match node.child_by_field_name("result") {
        Some(result) => format!("{params} {}", flat(result, src)),
        None => params,
    }
}

/// The type a method is declared on: `(s *Server)` gives `Server`.
pub fn receiver_type(node: Node, src: &str) -> Option<String> {
    let receiver = node.child_by_field_name("receiver")?;
    let declaration = named(receiver).into_iter().next()?;
    let mut ty = declaration.child_by_field_name("type")?;
    loop {
        match ty.kind() {
            "pointer_type" | "parenthesized_type" => ty = named(ty).into_iter().next()?,
            "generic_type" => ty = ty.child_by_field_name("type")?,
            _ => return Some(text(ty, src).to_string()),
        }
    }
}

fn push(
    out: &mut Vec<Symbol>,
    name: Node,
    src: &str,
    kind: ItemKind,
    detail: String,
    depth: usize,
) {
    out.push(Symbol {
        name: text(name, src).to_string(),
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
    collect(tree.root_node(), src, 0, &mut out);
    // A method goes under its type, as IntelliJ shows it, when the type is in the file.
    let mut methods: Vec<(String, Symbol)> = Vec::new();
    let root = tree.root_node();
    for node in named(root) {
        if node.kind() != "method_declaration" {
            continue;
        }
        let (Some(name), Some(owner)) =
            (node.child_by_field_name("name"), receiver_type(node, src))
        else {
            continue;
        };
        methods.push((
            owner,
            Symbol {
                name: text(name, src).to_string(),
                kind: ItemKind::Method,
                detail: signature(node, src),
                range: name.byte_range(),
                depth: 1,
            },
        ));
    }
    for (owner, mut method) in methods {
        if out.len() >= MAX_SYMBOLS {
            break;
        }
        let at = out
            .iter()
            .position(|s| s.depth == 0 && s.name == owner && s.kind != ItemKind::Function);
        match at {
            Some(at) => {
                let end = out[at + 1..]
                    .iter()
                    .position(|s| s.depth == 0)
                    .map_or(out.len(), |i| at + 1 + i);
                out.insert(end, method);
            }
            None => {
                method.depth = 0;
                method.detail = format!("({owner}) {}", method.detail);
                out.push(method);
            }
        }
    }
    out
}

fn collect(parent: Node, src: &str, depth: usize, out: &mut Vec<Symbol>) {
    for node in named(parent) {
        if out.len() >= MAX_SYMBOLS {
            return;
        }
        match node.kind() {
            "function_declaration" => {
                if let Some(name) = node.child_by_field_name("name") {
                    push(
                        out,
                        name,
                        src,
                        ItemKind::Function,
                        signature(node, src),
                        depth,
                    );
                }
            }
            "type_declaration" => collect(node, src, depth, out),
            "type_spec" | "type_alias" => {
                let (Some(name), ty) = (
                    node.child_by_field_name("name"),
                    node.child_by_field_name("type"),
                ) else {
                    continue;
                };
                let kind = match ty.map(|t| t.kind()) {
                    Some("struct_type") => ItemKind::Class,
                    Some("interface_type") => ItemKind::Interface,
                    _ => ItemKind::Class,
                };
                let detail = match ty.map(|t| t.kind()) {
                    Some("struct_type") => "struct".to_string(),
                    Some("interface_type") => "interface".to_string(),
                    _ => ty.map(|t| flat(t, src)).unwrap_or_default(),
                };
                push(out, name, src, kind, detail, depth);
                if let Some(ty) = ty {
                    members(ty, src, depth + 1, out);
                }
            }
            "const_declaration" | "var_declaration" | "var_spec_list" => {
                collect(node, src, depth, out)
            }
            "const_spec" | "var_spec" => {
                let kind = if node.kind() == "const_spec" {
                    ItemKind::Constant
                } else {
                    ItemKind::Variable
                };
                let detail = node
                    .child_by_field_name("type")
                    .map(|t| flat(t, src))
                    .unwrap_or_default();
                for name in all_of(node, "name") {
                    push(out, name, src, kind, detail.clone(), depth);
                }
            }
            _ => {}
        }
    }
}

/// The fields of a struct, the methods of an interface.
fn members(ty: Node, src: &str, depth: usize, out: &mut Vec<Symbol>) {
    let list = match ty.kind() {
        "struct_type" => named(ty)
            .into_iter()
            .find(|n| n.kind() == "field_declaration_list"),
        "interface_type" => Some(ty),
        _ => None,
    };
    let Some(list) = list else {
        return;
    };
    for member in named(list) {
        match member.kind() {
            "field_declaration" => {
                let ty = member.child_by_field_name("type");
                let detail = ty.map(|t| flat(t, src)).unwrap_or_default();
                let names = all_of(member, "name");
                if names.is_empty() {
                    // An embedded type is named after its type.
                    if let Some(ty) = ty {
                        push(out, ty, src, ItemKind::Property, "embedded".into(), depth);
                    }
                }
                for name in names {
                    push(out, name, src, ItemKind::Property, detail.clone(), depth);
                }
            }
            "method_elem" => {
                if let Some(name) = member.child_by_field_name("name") {
                    push(
                        out,
                        name,
                        src,
                        ItemKind::Method,
                        signature(member, src),
                        depth,
                    );
                }
            }
            _ => {}
        }
    }
}

// ---- Names -------------------------------------------------------------------------------

fn is_name(node: Node) -> bool {
    matches!(
        node.kind(),
        "identifier" | "type_identifier" | "field_identifier" | "package_identifier" | "label_name"
    )
}

/// The name under the caret, or just before it.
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

/// A field or a method: a name after a dot.
fn is_member(node: Node) -> bool {
    node.kind() == "field_identifier"
}

/// Every place of the file with the name under the caret: a fallback until the server answers.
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
    /// Where the name can be used: the whole file for a name of the package, the enclosing
    /// block for a local.
    scope: Range<usize>,
}

fn enclosing_block(node: Node) -> Range<usize> {
    let mut current = node.parent();
    while let Some(n) = current {
        if matches!(
            n.kind(),
            "block"
                | "function_declaration"
                | "method_declaration"
                | "func_literal"
                | "for_statement"
                | "if_statement"
                | "expression_switch_statement"
                | "type_switch_statement"
                | "communication_case"
                | "expression_case"
                | "type_case"
        ) {
            return n.byte_range();
        }
        current = n.parent();
    }
    FILE
}

/// Whether a declaration is at the level of the package.
fn top_level(node: Node) -> bool {
    let mut current = node.parent();
    while let Some(n) = current {
        match n.kind() {
            "source_file" => return true,
            "block" | "func_literal" | "function_declaration" | "method_declaration" => {
                return false;
            }
            _ => current = n.parent(),
        }
    }
    true
}

fn declarations(tree: &Tree, src: &str) -> Vec<Declaration> {
    let mut out = Vec::new();
    declare(tree.root_node(), src, &mut out);
    out
}

fn declare(node: Node, src: &str, out: &mut Vec<Declaration>) {
    let mut add = |name: Node, kind: ItemKind, detail: String, scope: Range<usize>| {
        if text(name, src) != "_" {
            out.push(Declaration {
                name: name.byte_range(),
                kind,
                detail,
                scope,
            });
        }
    };
    let ty = |n: Node| {
        n.child_by_field_name("type")
            .map(|t| flat(t, src))
            .unwrap_or_default()
    };
    match node.kind() {
        "function_declaration" => {
            if let Some(name) = node.child_by_field_name("name") {
                add(name, ItemKind::Function, signature(node, src), FILE);
            }
        }
        "method_declaration" => {
            if let Some(name) = node.child_by_field_name("name") {
                add(name, ItemKind::Method, signature(node, src), FILE);
            }
        }
        "type_spec" | "type_alias" => {
            if let Some(name) = node.child_by_field_name("name") {
                let kind = match node.child_by_field_name("type").map(|t| t.kind()) {
                    Some("interface_type") => ItemKind::Interface,
                    _ => ItemKind::Class,
                };
                let scope = if top_level(node) {
                    FILE
                } else {
                    enclosing_block(node)
                };
                add(name, kind, String::new(), scope);
            }
        }
        "const_spec" | "var_spec" => {
            let kind = if node.kind() == "const_spec" {
                ItemKind::Constant
            } else {
                ItemKind::Variable
            };
            let scope = if top_level(node) {
                FILE
            } else {
                enclosing_block(node)
            };
            for name in all_of(node, "name") {
                add(name, kind, ty(node), scope.clone());
            }
        }
        "parameter_declaration" | "variadic_parameter_declaration" => {
            for name in all_of(node, "name") {
                add(name, ItemKind::Parameter, ty(node), enclosing_block(node));
            }
        }
        "short_var_declaration" | "range_clause" | "receive_statement" => {
            if let Some(left) = node.child_by_field_name("left") {
                let names = if left.kind() == "expression_list" {
                    named(left)
                } else {
                    vec![left]
                };
                for name in names.into_iter().filter(|n| n.kind() == "identifier") {
                    add(
                        name,
                        ItemKind::Variable,
                        String::new(),
                        enclosing_block(node),
                    );
                }
            }
        }
        "field_declaration" => {
            for name in all_of(node, "name") {
                add(name, ItemKind::Property, ty(node), FILE);
            }
        }
        "method_elem" => {
            if let Some(name) = node.child_by_field_name("name") {
                add(name, ItemKind::Method, signature(node, src), FILE);
            }
        }
        _ => {}
    }
    for child in named(node) {
        declare(child, src, out);
    }
}

/// Where the name under the caret is declared in the file: the closest local before it, else
/// a name of the package.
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
        .filter(|d| !member || matches!(d.kind, ItemKind::Property | ItemKind::Method))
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
    "break",
    "case",
    "chan",
    "const",
    "continue",
    "default",
    "defer",
    "else",
    "fallthrough",
    "for",
    "func",
    "go",
    "goto",
    "if",
    "import",
    "interface",
    "map",
    "package",
    "range",
    "return",
    "select",
    "struct",
    "switch",
    "type",
    "var",
];

/// The predeclared names of Go.
const BUILTINS: &[(&str, ItemKind)] = &[
    ("bool", ItemKind::Class),
    ("byte", ItemKind::Class),
    ("error", ItemKind::Interface),
    ("float64", ItemKind::Class),
    ("int", ItemKind::Class),
    ("int64", ItemKind::Class),
    ("rune", ItemKind::Class),
    ("string", ItemKind::Class),
    ("uint", ItemKind::Class),
    ("any", ItemKind::Interface),
    ("true", ItemKind::Constant),
    ("false", ItemKind::Constant),
    ("nil", ItemKind::Constant),
    ("iota", ItemKind::Constant),
    ("append", ItemKind::Function),
    ("cap", ItemKind::Function),
    ("clear", ItemKind::Function),
    ("close", ItemKind::Function),
    ("copy", ItemKind::Function),
    ("delete", ItemKind::Function),
    ("len", ItemKind::Function),
    ("make", ItemKind::Function),
    ("max", ItemKind::Function),
    ("min", ItemKind::Function),
    ("new", ItemKind::Function),
    ("panic", ItemKind::Function),
    ("print", ItemKind::Function),
    ("println", ItemKind::Function),
    ("recover", ItemKind::Function),
];

/// Code templates: (trigger, text with `$0` where the caret goes, key of the description).
const SNIPPETS: &[(&str, &str, &str)] = &[
    ("func", "func $0() {\n\t\n}", "go.snippet.func"),
    ("main", "func main() {\n\t$0\n}", "go.snippet.main"),
    (
        "test",
        "func Test$0(t *testing.T) {\n\t\n}",
        "go.snippet.test",
    ),
    (
        "iferr",
        "if err != nil {\n\treturn $0err\n}",
        "go.snippet.iferr",
    ),
    ("forr", "for _, $0 := range  {\n\t\n}", "go.snippet.forr"),
    ("st", "type $0 struct {\n\t\n}", "go.snippet.struct"),
    (
        "interface",
        "type $0 interface {\n\t\n}",
        "go.snippet.interface",
    ),
    ("meth", "func (r *$0) () {\n\t\n}", "go.snippet.method"),
    ("pf", "fmt.Printf(\"$0\\n\", )", "go.snippet.printf"),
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
            "comment" | "interpreted_string_literal" | "raw_string_literal" | "rune_literal"
        ) {
            return n.start_byte() < offset;
        }
        node = n.parent();
    }
    false
}

/// Keywords, snippets, the predeclared names and the names of the file. After `.` only the
/// server knows the members: nothing then.
pub fn complete(src: &str, offset: usize, explicit: bool) -> Option<Completion> {
    let offset = offset.min(src.len());
    let from = word_start(src, offset);
    let typed = &src[from..offset];
    if src[..from].ends_with('.') || (typed.is_empty() && !explicit) {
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
            || matches!(d.kind, ItemKind::Property | ItemKind::Method)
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
    for (name, kind) in BUILTINS {
        if seen.insert((*name).to_string()) {
            let mut item = CompletionItem::new(*name, *kind).rank(40);
            if *kind == ItemKind::Function && !src[offset..].starts_with('(') {
                item = item.insert(format!("{name}()"), Some(name.len() + 1));
            }
            items.push(item);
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
#[path = "../../../test/languages/go/analysis/tests.rs"]
mod tests;
