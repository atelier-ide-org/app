//! Change Signature (Ctrl+F6) done by the IDE, for JavaScript, TypeScript and Rust: the function
//! at the caret is read with tree-sitter, then its name and its parameters change in the
//! declaration, and at each call the language finds (its usages), the arguments follow the
//! parameters: moved, removed, or added with the value given for the calls.
//!
//! What it does not know: a function passed around and called under another name, calls the
//! usages do not find, arguments spread from an array, and a parameter renamed inside a nested
//! function that declares the same name.

use crate::languages::TextEdit;
use std::{ops::Range, path::Path};
use tree_sitter::{Node, Parser, Tree};

/// The grammar a file is read with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grammar {
    JavaScript,
    TypeScript,
    Tsx,
    Rust,
}

impl Grammar {
    /// The grammar of a document, as `project::language` names its language.
    pub fn of(language: &str, path: Option<&Path>) -> Option<Self> {
        let extension = path
            .and_then(|p| p.extension())
            .map(|e| e.to_string_lossy().to_ascii_lowercase());
        match (language, extension.as_deref()) {
            ("rs", _) => Some(Self::Rust),
            ("ts", Some("tsx")) => Some(Self::Tsx),
            ("ts", _) => Some(Self::TypeScript),
            ("js" | "jsx", _) => Some(Self::JavaScript),
            ("tsx", _) => Some(Self::Tsx),
            _ => None,
        }
    }

    fn parse(self, text: &str) -> Option<Tree> {
        let mut parser = Parser::new();
        let language = match self {
            Self::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Self::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Self::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
            Self::Rust => tree_sitter_rust::LANGUAGE.into(),
        };
        parser.set_language(&language).ok()?;
        parser.parse(text, None)
    }

    pub fn is_rust(self) -> bool {
        self == Self::Rust
    }

    /// What a call gives for a parameter it has no value for, when a later one has a value.
    pub fn placeholder(self) -> &'static str {
        if self.is_rust() {
            "todo!()"
        } else {
            "undefined"
        }
    }
}

/// A parameter of the declaration: its text (`a: u32`, `b = 1`) and its name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    pub text: String,
    pub name: String,
    /// Where the body uses it: the byte range of each name, and whether it is a shorthand
    /// (`{ a }`) that becomes `a: b` when renamed.
    pub usages: Vec<(Range<usize>, bool)>,
}

/// A function or a method, as its declaration has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub name: String,
    pub name_range: Range<usize>,
    /// The text between the parentheses of the parameters.
    pub list: Range<usize>,
    /// The receiver, which the calls give before the parentheses: `&self` in Rust, `this: T` in
    /// TypeScript. It stays first.
    pub receiver: Option<String>,
    pub parameters: Vec<Parameter>,
    pub grammar: Grammar,
}

/// A parameter of the new signature: the one it was (its index in the declaration), or a new one
/// with the value the calls give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewParameter {
    pub origin: Option<usize>,
    pub text: String,
    /// The argument of the calls for a new parameter; for one that was there, unused.
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub name: String,
    pub parameters: Vec<NewParameter>,
}

const FUNCTIONS: [&str; 11] = [
    "function_declaration",
    "generator_function_declaration",
    "function_expression",
    "function",
    "arrow_function",
    "method_definition",
    "method_signature",
    "abstract_method_signature",
    "function_signature",
    "function_item",
    "function_signature_item",
];

const COMMENTS: [&str; 4] = ["comment", "line_comment", "block_comment", "attribute_item"];

/// The name of a parameter from its text: `mut a: u32` is `a`, `...rest` is `rest`, `{ a }` has
/// none.
pub fn parameter_name(text: &str) -> String {
    let mut rest = text.trim();
    loop {
        let before = rest;
        for prefix in [
            "...",
            "mut ",
            "ref ",
            "readonly ",
            "public ",
            "private ",
            "protected ",
            "override ",
        ] {
            if let Some(after) = rest.strip_prefix(prefix) {
                rest = after.trim_start();
            }
        }
        if rest == before {
            break;
        }
    }
    rest.chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
        .collect()
}

/// The name of a function node: its own, or the one of the variable, the property or the field
/// it is the value of (`const f = () => …`).
fn function_name(node: Node) -> Option<Node> {
    if let Some(name) = node.child_by_field_name("name") {
        return Some(name);
    }
    let parent = node.parent()?;
    match parent.kind() {
        "variable_declarator" => parent.child_by_field_name("name"),
        "pair" => parent.child_by_field_name("key"),
        "assignment_expression" => parent.child_by_field_name("left"),
        "public_field_definition" | "field_definition" => parent
            .child_by_field_name("name")
            .or_else(|| parent.child_by_field_name("property")),
        _ => None,
    }
    .filter(|n| matches!(n.kind(), "identifier" | "property_identifier"))
}

/// The function whose declaration holds `offset`: its name, or its header up to the end of its
/// parameters. Not its body: there, a call is not the function around it.
pub fn declaration_at(text: &str, offset: usize, grammar: Grammar) -> Option<Declaration> {
    let tree = grammar.parse(text)?;
    let offset = offset.min(text.len());
    let mut node = tree.root_node().descendant_for_byte_range(offset, offset)?;
    loop {
        if FUNCTIONS.contains(&node.kind())
            && let Some(parameters) = node.child_by_field_name("parameters")
            && let Some(name) = function_name(node)
        {
            let header = node.start_byte().min(name.start_byte())..parameters.end_byte();
            if header.contains(&offset)
                || offset == header.end
                || name.byte_range().contains(&offset)
            {
                return Some(read_declaration(text, node, name, parameters, grammar));
            }
        }
        // The name of a variable whose value is a function.
        if node.kind() == "variable_declarator"
            && let Some(value) = node.child_by_field_name("value")
            && FUNCTIONS.contains(&value.kind())
            && let Some(parameters) = value.child_by_field_name("parameters")
            && let Some(name) = node.child_by_field_name("name")
            && (name.start_byte()..=name.end_byte()).contains(&offset)
        {
            return Some(read_declaration(text, value, name, parameters, grammar));
        }
        node = node.parent()?;
    }
}

fn read_declaration(
    text: &str,
    function: Node,
    name: Node,
    parameters: Node,
    grammar: Grammar,
) -> Declaration {
    let open = parameters.start_byte() + 1;
    let close = parameters.end_byte().saturating_sub(1).max(open);
    let mut receiver = None;
    let mut list = Vec::new();
    let mut cursor = parameters.walk();
    for child in parameters.named_children(&mut cursor) {
        if COMMENTS.contains(&child.kind()) {
            continue;
        }
        let item = text[child.byte_range()].to_string();
        let this = item.trim_start().starts_with("this") && parameter_name(&item) == "this";
        if child.kind() == "self_parameter" || (this && list.is_empty() && receiver.is_none()) {
            receiver = Some(item);
            continue;
        }
        let name = parameter_name(&item);
        list.push(Parameter {
            text: item,
            usages: Vec::new(),
            name,
        });
    }
    if let Some(body) = function.child_by_field_name("body") {
        for parameter in &mut list {
            if !parameter.name.is_empty() {
                collect_usages(body, text, &parameter.name, &mut parameter.usages);
            }
        }
    }
    Declaration {
        name: text[name.byte_range()].to_string(),
        name_range: name.byte_range(),
        list: open..close,
        receiver,
        parameters: list,
        grammar,
    }
}

/// The identifiers of the body that are `name`: not a property after a dot, not a key.
fn collect_usages(node: Node, text: &str, name: &str, out: &mut Vec<(Range<usize>, bool)>) {
    match node.kind() {
        "identifier" if &text[node.byte_range()] == name => {
            let shorthand = node
                .parent()
                .is_some_and(|p| p.kind() == "shorthand_field_initializer");
            out.push((node.byte_range(), shorthand));
        }
        "shorthand_property_identifier" if &text[node.byte_range()] == name => {
            out.push((node.byte_range(), true));
        }
        _ => {
            let mut cursor = node.walk();
            for child in node.children(&mut cursor) {
                collect_usages(child, text, name, out);
            }
        }
    }
}

// ---- Lists of parameters and arguments ------------------------------------------------------

/// The items of a list separated by commas (the text between parentheses), as trimmed ranges:
/// the commas in brackets, strings and comments do not count. `angles` counts `<…>` as brackets
/// (the types of parameters); `rust` reads `'a` as a lifetime, not a string.
pub fn split_list(inner: &str, angles: bool, rust: bool) -> Vec<Range<usize>> {
    let bytes = inner.as_bytes();
    let mut items = Vec::new();
    let mut depth = 0usize;
    let mut angle = 0usize;
    let mut start = 0;
    let mut i = 0;
    let push = |from: usize, to: usize, items: &mut Vec<Range<usize>>| {
        let piece = &inner[from..to];
        let lead = piece.len() - piece.trim_start().len();
        let trail = piece.trim_end().len();
        if trail > lead {
            items.push(from + lead..from + trail);
        } else {
            items.push(from..from);
        }
    };
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            b'"' | b'`' => i = skip_string(bytes, i, c),
            b'\'' => {
                // A char of Rust is `'x'` or `'\n'`; else a lifetime.
                let char_literal = !rust
                    || bytes.get(i + 2) == Some(&b'\'')
                    || (bytes.get(i + 1) == Some(&b'\\') && inner[i + 2..].find('\'').is_some());
                if char_literal {
                    i = skip_string(bytes, i, c);
                }
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            b'<' if angles => angle += 1,
            // `=>` of an arrow function is not the end of a type.
            b'>' if angles && i > 0 && bytes[i - 1] != b'=' => angle = angle.saturating_sub(1),
            b',' if depth == 0 && angle == 0 => {
                push(start, i, &mut items);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    push(start, inner.len(), &mut items);
    // A trailing comma leaves an empty last item; a list of nothing has no item.
    if items.last().is_some_and(|r| r.is_empty()) {
        items.pop();
    }
    items
}

/// The index of the closing quote of the string opened at `at`, escapes skipped.
fn skip_string(bytes: &[u8], at: usize, quote: u8) -> usize {
    let mut i = at + 1;
    while i < bytes.len() {
        match bytes[i] {
            b'\\' => i += 1,
            c if c == quote => return i,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

/// The text between the parentheses with new items, in the style of the old: one item a line
/// when the list was written so, with its trailing comma.
pub fn rewrite_list(inner: &str, items: &[String]) -> String {
    if !inner.contains('\n') {
        return items.join(", ");
    }
    if items.is_empty() {
        return String::new();
    }
    let first = inner.trim_start_matches([' ', '\t', '\r', '\n']);
    let lead = &inner[..inner.len() - first.len()];
    let indent = lead.rsplit('\n').next().unwrap_or("");
    let closing = inner
        .rsplit('\n')
        .next()
        .filter(|l| l.trim().is_empty())
        .unwrap_or("");
    let trailing = inner.trim_end().ends_with(',');
    let mut out = String::new();
    for (n, item) in items.iter().enumerate() {
        out.push('\n');
        out.push_str(indent);
        out.push_str(item);
        if n + 1 < items.len() || trailing {
            out.push(',');
        }
    }
    out.push('\n');
    out.push_str(closing);
    out
}

/// The text between the parentheses of the call after a name that ends at `name_end`, with the
/// type arguments between (`f::<T>(…)`, `f<T>(…)`). None when the name is not called there.
pub fn call_arguments(text: &str, name_end: usize, rust: bool) -> Option<Range<usize>> {
    let bytes = text.as_bytes();
    let skip_space = |mut i: usize| {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        i
    };
    let mut i = skip_space(name_end);
    if text[i..].starts_with("::<") {
        i += 2;
    }
    if bytes.get(i) == Some(&b'<') {
        let mut depth = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'<' => depth += 1,
                b'>' => {
                    depth -= 1;
                    if depth == 0 {
                        break;
                    }
                }
                b'(' | b')' | b';' | b'{' | b'}' => return None,
                _ => {}
            }
            i += 1;
        }
        i = skip_space(i + 1);
    }
    if bytes.get(i) != Some(&b'(') {
        return None;
    }
    let open = i + 1;
    let mut depth = 0usize;
    let mut j = open;
    while j < bytes.len() {
        let c = bytes[j];
        match c {
            b'"' | b'`' => j = skip_string(bytes, j, c),
            b'\''
                if !rust
                    || bytes.get(j + 2) == Some(&b'\'')
                    || bytes.get(j + 1) == Some(&b'\\') =>
            {
                j = skip_string(bytes, j, c)
            }
            b'(' | b'[' | b'{' => depth += 1,
            b')' if depth == 0 => return Some(open..j),
            b')' | b']' | b'}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        j += 1;
    }
    None
}

/// The arguments of a call for the new signature. `shift` arguments come before the ones of the
/// parameters (the receiver of `Type::method(x, …)`) and stay. An argument the call did not give
/// stays out while no later one is given, else it is `placeholder`; a new parameter without a
/// value is like one not given.
pub fn arguments_for(
    old: &[String],
    plan: &Plan,
    old_count: usize,
    shift: usize,
    placeholder: &str,
) -> Vec<String> {
    let mut out: Vec<String> = old.iter().take(shift).cloned().collect();
    let mut wanted: Vec<Option<String>> = plan
        .parameters
        .iter()
        .map(|p| match p.origin {
            Some(i) => old.get(shift + i).cloned(),
            None => Some(p.value.trim().to_string()).filter(|v| !v.is_empty()),
        })
        .collect();
    // Arguments beyond the parameters (a function that reads `arguments`) stay at the end.
    let extra: Vec<String> = old.iter().skip(shift + old_count).cloned().collect();
    if extra.is_empty() {
        while wanted.last().is_some_and(Option::is_none) {
            wanted.pop();
        }
    }
    out.extend(
        wanted
            .into_iter()
            .map(|a| a.unwrap_or_else(|| placeholder.to_string())),
    );
    out.extend(extra);
    out
}

/// The edits of a call or a mention of the function, its name at `name`: the new name, and the
/// new arguments when it is called there.
pub fn usage_edits(
    text: &str,
    name: Range<usize>,
    declaration: &Declaration,
    plan: &Plan,
) -> Vec<TextEdit> {
    let mut edits = Vec::new();
    if plan.name != declaration.name {
        edits.push(TextEdit {
            range: name.clone(),
            new_text: plan.name.clone(),
        });
    }
    let rust = declaration.grammar.is_rust();
    let Some(inner) = call_arguments(text, name.end, rust) else {
        return edits;
    };
    let old: Vec<String> = split_list(&text[inner.clone()], false, rust)
        .into_iter()
        .map(|r| text[inner.start + r.start..inner.start + r.end].to_string())
        .collect();
    // `Type::method(x, …)` gives the receiver as the first argument.
    let shift = usize::from(
        rust && declaration.receiver.is_some() && text[..name.start].trim_end().ends_with("::"),
    );
    let new = arguments_for(
        &old,
        plan,
        declaration.parameters.len(),
        shift,
        declaration.grammar.placeholder(),
    );
    if new != old {
        edits.push(TextEdit {
            range: inner.clone(),
            new_text: rewrite_list(&text[inner], &new),
        });
    }
    edits
}

/// The edits of the declaration: its name, its parameters, and the parameters renamed in its
/// body.
pub fn declaration_edits(text: &str, declaration: &Declaration, plan: &Plan) -> Vec<TextEdit> {
    let mut edits = Vec::new();
    if plan.name != declaration.name {
        edits.push(TextEdit {
            range: declaration.name_range.clone(),
            new_text: plan.name.clone(),
        });
    }
    let mut items: Vec<String> = declaration.receiver.iter().cloned().collect();
    items.extend(plan.parameters.iter().map(|p| p.text.trim().to_string()));
    let old: Vec<String> = declaration
        .receiver
        .iter()
        .cloned()
        .chain(declaration.parameters.iter().map(|p| p.text.clone()))
        .collect();
    if items != old {
        edits.push(TextEdit {
            range: declaration.list.clone(),
            new_text: rewrite_list(&text[declaration.list.clone()], &items),
        });
    }
    for parameter in &plan.parameters {
        let Some(old) = parameter.origin.and_then(|i| declaration.parameters.get(i)) else {
            continue;
        };
        let new = parameter_name(&parameter.text);
        if new.is_empty() || old.name.is_empty() || new == old.name {
            continue;
        }
        for (range, shorthand) in &old.usages {
            edits.push(TextEdit {
                range: range.clone(),
                new_text: if *shorthand {
                    format!("{}: {new}", old.name)
                } else {
                    new.clone()
                },
            });
        }
    }
    edits
}

/// What the calls give for a new parameter: its value, else its name, to be replaced by the
/// user (the calls are then shown with it selected); the placeholder of the grammar when the
/// parameter has no name (a pattern).
pub fn value_at_calls(text: &str, value: &str, grammar: Grammar) -> String {
    let value = value.trim();
    if !value.is_empty() {
        return value.to_string();
    }
    match parameter_name(text) {
        name if name.is_empty() => grammar.placeholder().to_string(),
        name => name,
    }
}

/// Where the `placeholders` given as arguments are once the edits are made: the items of the
/// lists the edits write, the edits whose range is in `skip` (the declaration) left out. The
/// edits do not overlap.
pub fn placeholder_ranges(
    edits: &[TextEdit],
    skip: &[Range<usize>],
    placeholders: &[String],
    rust: bool,
) -> Vec<Range<usize>> {
    let mut sorted: Vec<&TextEdit> = edits.iter().collect();
    sorted.sort_by_key(|e| (e.range.start, e.range.end));
    let mut shift: isize = 0;
    let mut out = Vec::new();
    for edit in sorted {
        let start = (edit.range.start as isize + shift).max(0) as usize;
        if !skip.contains(&edit.range) {
            for item in split_list(&edit.new_text, false, rust) {
                if placeholders
                    .iter()
                    .any(|p| *p == edit.new_text[item.clone()])
                {
                    out.push(start + item.start..start + item.end);
                }
            }
        }
        shift += edit.new_text.len() as isize - edit.range.len() as isize;
    }
    out
}

/// Why a plan cannot be made, before anything changes.
pub fn check(plan: &Plan) -> Result<(), String> {
    let valid = |name: &str| {
        !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || c == '_' || c == '$')
    };
    if !valid(plan.name.trim()) {
        return Err(trf!("change_signature_bad_name", name = plan.name.trim()));
    }
    if let Some(empty) = plan
        .parameters
        .iter()
        .position(|p| p.text.trim().is_empty())
    {
        return Err(trf!("change_signature_empty_parameter", index = empty + 1));
    }
    let mut names: Vec<String> = plan
        .parameters
        .iter()
        .map(|p| parameter_name(&p.text))
        .filter(|n| !n.is_empty())
        .collect();
    names.sort();
    if let Some(twice) = names.windows(2).find(|w| w[0] == w[1]) {
        return Err(trf!("change_signature_twice", name = twice[0]));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../test/languages/change_signature/tests.rs"]
mod tests;
