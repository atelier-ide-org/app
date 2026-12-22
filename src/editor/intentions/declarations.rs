//! The intentions on declarations: `let` into `const`, the type of a variable written or `var`,
//! object destructuring and shorthand properties, `val` and `var` in Kotlin, a swap through a
//! temporary into a tuple assignment, the visibility of a Rust item, `const fn`,
//! `#[derive(Debug)]`, `@Override` and `static` in Java, `-> None`, `lambda` and `def` in
//! Python, the return type and `any` in TypeScript, default and named exports, the method
//! shorthand.

use super::code::{assignment, enclosing_function, has_word, identifier, of};
use super::literals::parse_integer;
use super::syntax::{Kind, Token, enclosing_brace, indent_of, matching_close, py_block, tokens};
use super::{INDENT, fix, is_js, line_range};
use crate::languages::QuickFix;
use std::ops::Range;

/// The intentions of this module for the caret at `column` of `line`.
pub(super) fn intentions(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if is_js(language) {
        found.extend(let_to_const(text, line));
        found.extend(destructure(text, line));
        property_shorthand(text, line, column, found);
        expand_shorthand(text, line, column, found);
        found.extend(swap(text, line, language));
        exports(text, line, found);
        found.extend(method_shorthand(text, line));
    }
    if matches!(language, "ts" | "tsx") {
        return_type(text, line, found);
        found.extend(add_any(text, line, column));
    }
    match language {
        "rs" => {
            found.extend(rust_type(text, line));
            rust_item(text, line, found);
        }
        "java" | "cs" => {
            found.extend(explicit_type(text, line, language));
            found.extend(to_var(text, line, language));
            if language == "java" {
                found.extend(add_override(text, line));
            }
            found.extend(make_static(text, line, language));
        }
        "kt" => kotlin_mutability(text, line, found),
        "py" => {
            found.extend(swap(text, line, language));
            found.extend(return_none(text, line));
            found.extend(lambda_to_def(text, line));
            found.extend(def_to_lambda(text, line));
        }
        _ => {}
    }
}

/// Whether the variable `name` is assigned in `code`: `name = …`, `name += …`, `name++`.
pub(super) fn reassigned(code: &str, name: &str, language: &str) -> bool {
    code.lines().any(|line| {
        let all = tokens(line, language);
        all.iter().enumerate().any(|(k, t)| {
            if t.kind != Kind::Word || of(line, t) != name {
                return false;
            }
            if k > 0 {
                match of(line, &all[k - 1]) {
                    "." => return false,
                    "++" | "--" => return true,
                    _ => {}
                }
            }
            all.get(k + 1).is_some_and(|n| {
                let s = of(line, n);
                matches!(s, "++" | "--") || n.kind == Kind::Stop && s.ends_with('=') && s != "=>"
            })
        })
    })
}

/// The parts of `code` between its commas at the top level.
fn top_parts(code: &str, language: &str) -> Vec<String> {
    let all = tokens(code, language);
    let mut parts = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for t in &all {
        match t.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ if depth == 0 && of(code, t) == "," => {
                parts.push(code[start..t.range.start].trim().to_string());
                start = t.range.end;
            }
            _ => {}
        }
    }
    parts.push(code[start..].trim().to_string());
    parts
}

/// `let x = 1;` becomes `const x = 1;` when `x` is not assigned again.
fn let_to_const(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let rest = content.trim().strip_prefix("let ")?;
    let all = tokens(rest, "js");
    let name = all.first().map(|t| of(rest, t))?;
    if !identifier(name) || top_parts(rest, "js").len() > 1 {
        return None;
    }
    assignment(&all, rest)?;
    if reassigned(&text[line.end..], name, "js") {
        return None;
    }
    let at = line.start + indent.len();
    Some(fix(
        tr!("intention_let_to_const").to_string(),
        at..at + 3,
        "const".to_string(),
    ))
}

/// The Rust type of a value whose type is plain: `1` is `i32`, `"a"` is `&str`.
fn type_of_rust_value(value: &str) -> Option<String> {
    let number = value.strip_prefix('-').unwrap_or(value);
    let all = tokens(value, "rs");
    let ty = match value {
        "true" | "false" => "bool",
        "String::new()" => "String",
        _ if value.starts_with("format!(") && value.ends_with(')') => "String",
        _ if value.starts_with("String::from(")
            && matching_close(value, "String::from".len(), "rs") == Some(value.len() - 1) =>
        {
            "String"
        }
        _ if value
            .strip_suffix(".to_string()")
            .or_else(|| value.strip_suffix(".to_owned()"))
            .is_some_and(|s| {
                let inner = tokens(s, "rs");
                s.starts_with('"') && inner.len() == 1 && inner[0].kind == Kind::Literal
            }) =>
        {
            "String"
        }
        _ if all.len() == 1 && all[0].kind == Kind::Literal && value.starts_with('"') => "&str",
        _ if all.len() == 1 && all[0].kind == Kind::Literal && value.starts_with("r\"") => "&str",
        _ if all.len() == 1 && all[0].kind == Kind::Literal && value.starts_with('\'') => "char",
        _ if number.starts_with(|c: char| c.is_ascii_digit()) => {
            if let Some((_, _, suffix)) = parse_integer(number, "rs") {
                return Some(if suffix.is_empty() { "i32" } else { suffix }.to_string());
            }
            let body = number
                .trim_end_matches("f32")
                .trim_end_matches("f64")
                .replace('_', "");
            if body.parse::<f64>().is_err() || !body.contains(['.', 'e', 'E']) {
                return None;
            }
            if number.ends_with("f32") {
                "f32"
            } else {
                "f64"
            }
        }
        _ => return None,
    };
    Some(ty.to_string())
}

/// In Rust, `let x = 1;` becomes `let x: i32 = 1;`.
fn rust_type(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let eq = trimmed.find(" = ")?;
    let head = &trimmed[..eq];
    let words: Vec<&str> = head.split_whitespace().collect();
    let name = match words[..] {
        ["let", name] | ["let", "mut", name] => name,
        _ => return None,
    };
    if !identifier(name) {
        return None;
    }
    let value = trimmed[eq + 3..].strip_suffix(';')?.trim();
    let ty = type_of_rust_value(value)?;
    let at = line.start + indent.len() + head.len();
    Some(fix(
        tr!("intention_add_type").to_string(),
        at..at,
        format!(": {ty}"),
    ))
}

/// The type of a Java or C# value whose type is plain: `1` is `int`, `new Foo()` is `Foo`.
fn type_of_value(value: &str, language: &str) -> Option<String> {
    let java = language == "java";
    let all = tokens(value, language);
    if matches!(value, "true" | "false") {
        return Some(if java { "boolean" } else { "bool" }.to_string());
    }
    if all.len() == 1 && all[0].kind == Kind::Literal {
        if value.starts_with("\"\"\"") {
            return None;
        }
        if value.starts_with('"') {
            return Some(if java { "String" } else { "string" }.to_string());
        }
        if value.starts_with('\'') {
            return Some("char".to_string());
        }
    }
    let number = value.strip_prefix('-').unwrap_or(value);
    if number.starts_with(|c: char| c.is_ascii_digit()) {
        if let Some((_, _, suffix)) = parse_integer(number, language) {
            let ty = match suffix.to_ascii_lowercase().as_str() {
                "" => "int",
                "l" => "long",
                "u" if !java => "uint",
                "ul" | "lu" if !java => "ulong",
                _ => return None,
            };
            return Some(ty.to_string());
        }
        let last = number.chars().last()?;
        let body =
            number.trim_end_matches(|c: char| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E'));
        if !body
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_' | 'e' | 'E' | '+' | '-'))
        {
            return None;
        }
        let ty = match last.to_ascii_lowercase() {
            'f' => "float",
            'd' => "double",
            'm' if !java => "decimal",
            c if c.is_ascii_digit() && number.contains(['.', 'e', 'E']) => "double",
            _ => return None,
        };
        return Some(ty.to_string());
    }
    let rest = value.strip_prefix("new ")?;
    let bracket = rest.find(['(', '['])?;
    let ty = rest[..bracket].trim();
    if ty.is_empty() || ty.contains("<>") || ty.contains(char::is_whitespace) && !ty.contains(", ")
    {
        return None;
    }
    let open = 4 + bracket;
    let close = matching_close(value, open, language)?;
    if value[open..].starts_with('(') {
        (close == value.len() - 1).then(|| ty.to_string())
    } else {
        let after = value[close + 1..].trim();
        let one = after.is_empty() || after.starts_with('{') && after.ends_with('}');
        one.then(|| format!("{ty}[]"))
    }
}

/// In Java and C#, `var x = 1;` becomes `int x = 1;`.
fn explicit_type(text: &str, line: &Range<usize>, language: &str) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let rest = trimmed.strip_prefix("final ").unwrap_or(trimmed);
    let declaration = rest.strip_prefix("var ")?;
    let (name, value) = declaration.split_once(" = ")?;
    if !identifier(name.trim()) {
        return None;
    }
    let ty = type_of_value(value.strip_suffix(';')?.trim(), language)?;
    let at = line.start + indent.len() + (trimmed.len() - rest.len());
    Some(fix(
        tr!("intention_explicit_type").to_string(),
        at..at + 3,
        ty,
    ))
}

/// In Java and C#, `Foo x = new Foo();` in a method becomes `var x = new Foo();`.
fn to_var(text: &str, line: &Range<usize>, language: &str) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let rest = trimmed.strip_prefix("final ").unwrap_or(trimmed);
    let statement = rest.strip_suffix(';')?;
    let all = tokens(statement, language);
    let eq = assignment(&all, statement)?;
    let left = statement[..all[eq].range.start].trim_end();
    let value = statement[all[eq].range.end..].trim();
    let name = left.rsplit(char::is_whitespace).next()?;
    let ty = left[..left.len() - name.len()].trim();
    const NOT_TYPES: [&str; 12] = [
        "var",
        "return",
        "public",
        "private",
        "protected",
        "static",
        "internal",
        "const",
        "new",
        "else",
        "case",
        "readonly",
    ];
    let first = ty
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .next()?;
    if !identifier(name) || ty.is_empty() || ty.contains(['(', '=']) || NOT_TYPES.contains(&first) {
        return None;
    }
    // A local variable: fields have no `var`.
    let start = line.start + indent.len();
    enclosing_function(text, start)?;
    let value = if let Some(after) = value.strip_prefix("new ")
        && let Some(diamond) = after.find("<>")
        && ty.contains('<')
        && after[..diamond] == ty[..ty.find('<')?]
    {
        format!("new {ty}{}", &after[diamond + 2..])
    } else if type_of_value(value, language).as_deref() == Some(ty) {
        value.to_string()
    } else {
        return None;
    };
    let prefix = &trimmed[..trimmed.len() - rest.len()];
    Some(fix(
        tr!("intention_to_var").to_string(),
        start..line.end,
        format!("{prefix}var {name} = {value};"),
    ))
}

/// One declarator `a = obj.a`: the name, the object and the property.
fn property_read(declarator: &str) -> Option<(&str, &str, &str)> {
    let (name, value) = declarator.split_once('=')?;
    let name = name.trim();
    let value = value.trim();
    let (object, property) = value.rsplit_once('.')?;
    let path = tokens(object, "js");
    let simple = !path.is_empty()
        && path.len() % 2 == 1
        && path.iter().enumerate().all(|(k, t)| {
            if k % 2 == 0 {
                t.kind == Kind::Word
            } else {
                of(object, t) == "."
            }
        });
    (identifier(name) && identifier(property) && simple && !value.starts_with('='))
        .then_some((name, object, property))
}

/// The declarators that read properties of one object: the object, the (name, property)
/// pairs, and whether the statement ends with `;`.
type Declarators = (String, Vec<(String, String)>, bool);

/// `const a = obj.a, b = obj.b;` (on one line or on lines that follow) becomes
/// `const { a, b } = obj;`.
fn destructure(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let keyword = ["const", "let", "var"]
        .into_iter()
        .find(|k| trimmed.strip_prefix(k).is_some_and(|r| r.starts_with(' ')))?;
    let parse = |statement: &str| -> Option<Declarators> {
        let rest = statement.strip_prefix(keyword)?.trim_start();
        let (rest, semicolon) = match rest.strip_suffix(';') {
            Some(r) => (r, true),
            None => (rest, false),
        };
        let mut object = None;
        let mut names = Vec::new();
        for part in top_parts(rest, "js") {
            let (name, from, property) = property_read(&part)?;
            if object.get_or_insert(from.to_string()) != from {
                return None;
            }
            names.push((name.to_string(), property.to_string()));
        }
        Some((object?, names, semicolon))
    };
    let (object, mut names, semicolon) = parse(trimmed)?;
    let mut end = line.end;
    while end < text.len() {
        let next = line_range(text, end + 1);
        let next_content = &text[next.clone()];
        if indent_of(next_content) != indent {
            break;
        }
        match parse(next_content.trim()) {
            Some((o, more, _)) if o == object => names.extend(more),
            _ => break,
        }
        end = next.end;
    }
    let fields: Vec<String> = names
        .into_iter()
        .map(|(name, property)| {
            if name == property {
                name
            } else {
                format!("{property}: {name}")
            }
        })
        .collect();
    let semicolon = if semicolon { ";" } else { "" };
    Some(fix(
        tr!("intention_destructure").to_string(),
        line.start + indent.len()..end,
        format!(
            "{keyword} {{ {} }} = {object}{semicolon}",
            fields.join(", ")
        ),
    ))
}

/// Whether the token is `{` or `,` (before a property) or `}` or `,` (after one).
fn opens_property(content: &str, token: &Token) -> bool {
    token.kind == Kind::Open('{') || of(content, token) == ","
}

fn closes_property(content: &str, token: &Token) -> bool {
    token.kind == Kind::Close('}') || of(content, token) == ","
}

/// `{ a: a }` becomes `{ a }`.
fn property_shorthand(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let all = tokens(content, "js");
    for k in 1..all.len().saturating_sub(3) {
        let (key, colon, value) = (&all[k], &all[k + 1], &all[k + 2]);
        if key.kind != Kind::Word
            || of(content, colon) != ":"
            || of(content, key) != of(content, value)
            || !identifier(of(content, key))
            || !opens_property(content, &all[k - 1])
            || !closes_property(content, &all[k + 3])
            || column < key.range.start
            || column > value.range.end
        {
            continue;
        }
        found.push(fix(
            tr!("intention_property_shorthand").to_string(),
            line.start + key.range.start..line.start + value.range.end,
            of(content, key).to_string(),
        ));
        return;
    }
}

/// `{ a }` becomes `{ a: a }`.
fn expand_shorthand(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let trimmed = content.trim_start();
    if trimmed.starts_with("import") || trimmed.starts_with("export") {
        return;
    }
    let all = tokens(content, "js");
    let Some(k) = all
        .iter()
        .position(|t| t.range.start <= column && column <= t.range.end && t.kind == Kind::Word)
    else {
        return;
    };
    let name = of(content, &all[k]);
    if k == 0
        || !identifier(name)
        || !opens_property(content, &all[k - 1])
        || all.get(k + 1).is_none_or(|t| !closes_property(content, t))
    {
        return;
    }
    // The `{` of the object, and what comes before it: an object is a value.
    let mut depth = 0;
    let Some(open) = (0..k).rev().find(|&j| {
        match all[j].kind {
            Kind::Close(_) => depth += 1,
            Kind::Open(_) if depth > 0 => depth -= 1,
            Kind::Open(_) => return true,
            _ => {}
        }
        false
    }) else {
        return;
    };
    let value = all[open].kind == Kind::Open('{')
        && open > 0
        && (matches!(all[open - 1].kind, Kind::Open('(' | '['))
            || matches!(
                of(content, &all[open - 1]),
                "=" | ":" | "," | "return" | "?"
            ));
    if !value {
        return;
    }
    let at = line.start + all[k].range.end;
    found.push(fix(
        tr!("intention_expand_shorthand").to_string(),
        at..at,
        format!(": {name}"),
    ));
}

/// In Kotlin, `val` becomes `var` and the other way round.
fn kotlin_mutability(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let at = line.start + indent_of(content).len();
    let trimmed = content.trim_start();
    let (title, keyword) = if trimmed.starts_with("val ") {
        (tr!("intention_make_mutable"), "var")
    } else if trimmed.starts_with("var ") {
        (tr!("intention_make_immutable"), "val")
    } else {
        return;
    };
    found.push(fix(title.to_string(), at..at + 3, keyword.to_string()));
}

/// An assignment `a = b` of one line, without `;` in Python: (target, value).
fn simple_assignment<'a>(statement: &'a str, language: &str) -> Option<(&'a str, &'a str)> {
    let statement = if language == "py" {
        statement
    } else {
        statement.strip_suffix(';')?
    };
    let (target, value) = statement.split_once(" = ")?;
    let plain = |s: &str| {
        !s.is_empty()
            && !s.contains(char::is_whitespace)
            && tokens(s, language)
                .iter()
                .all(|t| !matches!(t.kind, Kind::Stop | Kind::Op(_)))
    };
    (plain(target) && plain(value.trim())).then(|| (target, value.trim()))
}

/// `t = a`, `a = b` and `b = t` become `a, b = b, a` (`[a, b] = [b, a];` in JavaScript).
fn swap(text: &str, line: &Range<usize>, language: &str) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let first = if language == "py" {
        trimmed
    } else {
        ["const ", "let ", "var "]
            .iter()
            .find_map(|k| trimmed.strip_prefix(k))?
    };
    let (temporary, a) = simple_assignment(first, language)?;
    if !identifier(temporary) || line.end >= text.len() {
        return None;
    }
    let second = line_range(text, line.end + 1);
    if indent_of(&text[second.clone()]) != indent || second.end >= text.len() {
        return None;
    }
    let third = line_range(text, second.end + 1);
    if indent_of(&text[third.clone()]) != indent {
        return None;
    }
    let (a2, b) = simple_assignment(text[second.clone()].trim(), language)?;
    let (b2, t) = simple_assignment(text[third.clone()].trim(), language)?;
    if a2 != a || b2 != b || t != temporary || has_word(&text[third.end..], temporary) {
        return None;
    }
    let new_text = if language == "py" {
        format!("{a}, {b} = {b}, {a}")
    } else {
        // A line that starts with `[` would go on the statement before without its `;`.
        let before = text[..line.start].trim_end();
        if !before.is_empty() && !before.ends_with([';', '{', '}']) {
            return None;
        }
        format!("[{a}, {b}] = [{b}, {a}];")
    };
    Some(fix(
        tr!("intention_swap").to_string(),
        line.start + indent.len()..third.end,
        new_text,
    ))
}

/// The visibility a Rust line starts with: `pub `, `pub(crate) `…
fn rust_visibility(trimmed: &str) -> &str {
    ["pub(crate) ", "pub(super) ", "pub(self) ", "pub "]
        .into_iter()
        .find(|v| trimmed.starts_with(v))
        .unwrap_or("")
}

/// The line that holds the `{` of the block around `at`, trimmed.
fn block_head<'a>(text: &'a str, at: usize, language: &str) -> Option<&'a str> {
    let open = enclosing_brace(text, at, language)?;
    Some(text[line_range(text, open)].trim())
}

/// In Rust, an item or a field of a struct becomes public or private; a function `const`; a
/// struct or an enum gets `#[derive(Debug)]`.
fn rust_item(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let visibility = rust_visibility(trimmed);
    let rest = &trimmed[visibility.len()..];
    const ITEMS: [&str; 12] = [
        "fn ",
        "struct ",
        "enum ",
        "trait ",
        "const ",
        "static ",
        "type ",
        "mod ",
        "async fn ",
        "unsafe fn ",
        "union ",
        "use ",
    ];
    let item = ITEMS.iter().any(|k| rest.starts_with(k));
    let start = line.start + indent.len();
    let head = block_head(text, start, "rs");
    let in_struct = head.is_some_and(|h| h[rust_visibility(h).len()..].starts_with("struct "));
    let field = !item
        && in_struct
        && rest
            .split_once(':')
            .is_some_and(|(name, ty)| identifier(name.trim()) && !ty.starts_with(':'));
    if !item && !field {
        return;
    }
    // Items of a trait and of `impl Trait for T` have the visibility of the trait; those of a
    // function are seen only there.
    if let Some(h) = head {
        let h = &h[rust_visibility(h).len()..];
        if h.starts_with("trait ")
            || h.starts_with("unsafe trait ")
            || h.starts_with("impl") && has_word(h, "for")
            || has_word(h, "fn")
        {
            return;
        }
    }
    if visibility.is_empty() {
        found.push(fix(
            tr!("intention_make_public").to_string(),
            start..start,
            "pub ".to_string(),
        ));
    } else {
        found.push(fix(
            tr!("intention_make_private").to_string(),
            start..start + visibility.len(),
            String::new(),
        ));
    }
    if rest.starts_with("fn ") {
        let at = start + visibility.len();
        found.push(fix(
            tr!("intention_make_const_fn").to_string(),
            at..at,
            "const ".to_string(),
        ));
    }
    if rest.starts_with("struct ") || rest.starts_with("enum ") {
        found.extend(derive_debug(text, line));
    }
}

/// `#[derive(Debug)]` above a struct or an enum, or `Debug` in its `derive`.
fn derive_debug(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let indent = indent_of(&text[line.clone()]);
    let mut at = line.start;
    while at > 0 {
        let above = line_range(text, at - 1);
        let attribute = text[above.clone()].trim();
        if !attribute.starts_with("#[") {
            break;
        }
        if attribute.contains("derive(") {
            if has_word(attribute, "Debug") {
                return None;
            }
            let open = above.start + text[above.clone()].find("derive(")? + "derive".len();
            let close = matching_close(text, open, "rs")?;
            let inner = text[open + 1..close].trim();
            let new_text = if inner.is_empty() { "Debug" } else { ", Debug" };
            let end = open + 1 + text[open + 1..close].trim_end().len();
            return Some(fix(
                tr!("intention_derive_debug").to_string(),
                end..end,
                new_text.to_string(),
            ));
        }
        at = above.start;
    }
    Some(fix(
        tr!("intention_derive_debug").to_string(),
        line.start..line.start,
        format!("{indent}#[derive(Debug)]\n"),
    ))
}

/// The modifiers of Java and C# that are not a type.
const MODIFIERS: [&str; 15] = [
    "public",
    "protected",
    "private",
    "internal",
    "static",
    "final",
    "abstract",
    "synchronized",
    "native",
    "default",
    "strictfp",
    "virtual",
    "override",
    "async",
    "sealed",
];

/// A Java or C# method that opens on this line: its modifiers, its name, and its `{`.
fn method_head<'a>(text: &'a str, line: &Range<usize>) -> Option<(Vec<&'a str>, &'a str, usize)> {
    let content = &text[line.clone()];
    let trimmed = content.trim();
    if !trimmed.ends_with('{') || trimmed.starts_with(['@', '}']) {
        return None;
    }
    let paren = trimmed.find('(')?;
    let before = &trimmed[..paren];
    if before.contains(['=', '.']) {
        return None;
    }
    let words: Vec<&str> = before.split_whitespace().collect();
    const STATEMENTS: [&str; 14] = [
        "if",
        "for",
        "while",
        "switch",
        "catch",
        "synchronized",
        "try",
        "else",
        "do",
        "return",
        "new",
        "class",
        "foreach",
        "using",
    ];
    if words.first().is_none_or(|w| STATEMENTS.contains(w)) {
        return None;
    }
    let name = *words.last()?;
    let modifiers: Vec<&str> = words[..words.len() - 1]
        .iter()
        .copied()
        .filter(|w| MODIFIERS.contains(w))
        .collect();
    // A type besides the name: not a constructor.
    let typed = words[..words.len() - 1]
        .iter()
        .any(|w| !MODIFIERS.contains(w) && !w.starts_with('@'));
    if !identifier(name) || !typed {
        return None;
    }
    let open = line.start + content.rfind('{')?;
    Some((modifiers, name, open))
}

/// The annotations on the lines above `line`.
fn annotations_above<'a>(text: &'a str, line: &Range<usize>) -> Vec<&'a str> {
    let mut found = Vec::new();
    let mut at = line.start;
    while at > 0 {
        let above = line_range(text, at - 1);
        let t = text[above.clone()].trim();
        if !t.starts_with('@') {
            break;
        }
        found.push(t);
        at = above.start;
    }
    found
}

/// In Java, a method of a class that extends or implements another gets `@Override`.
fn add_override(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let (modifiers, _, _) = method_head(text, line)?;
    if modifiers.iter().any(|m| matches!(*m, "static" | "private")) {
        return None;
    }
    if annotations_above(text, line)
        .iter()
        .any(|a| a.starts_with("@Override"))
    {
        return None;
    }
    let content = &text[line.clone()];
    let head = block_head(text, line.start + indent_of(content).len(), "java")?;
    let inherits = (head.contains("class ") || head.contains("enum ") || head.contains("record "))
        && (has_word(head, "extends") || has_word(head, "implements"))
        || head.contains("new ") && head.ends_with(") {");
    if !inherits {
        return None;
    }
    Some(fix(
        tr!("intention_add_override").to_string(),
        line.start..line.start,
        format!("{}@Override\n", indent_of(content)),
    ))
}

/// The members of the class whose `{` is at `open`: its fields and its methods that are not
/// static, and its static methods.
fn class_members(text: &str, open: usize, language: &str) -> Option<(Vec<String>, Vec<String>)> {
    let close = matching_close(text, open, language)?;
    let mut members = Vec::new();
    let mut statics = Vec::new();
    let mut at = open + 1;
    while at < close {
        let rest = &text[at..close];
        let lead = rest.len() - rest.trim_start().len();
        if lead == rest.len() {
            break;
        }
        at += lead;
        let member = line_range(text, at);
        let line_text = text[at..member.end.min(close)].trim();
        let is_static = has_word(line_text, "static") || has_word(line_text, "const");
        if line_text.ends_with('{') {
            if let Some(paren) = line_text.find('(')
                && let Some(name) = line_text[..paren].split_whitespace().last()
            {
                if is_static {
                    statics.push(name.to_string());
                } else {
                    members.push(name.to_string());
                }
            }
            let brace = at + text[at..member.end].rfind('{')?;
            at = matching_close(text, brace, language)? + 1;
            continue;
        }
        if line_text.ends_with(';') && !is_static && !line_text.starts_with('@') {
            let declaration = line_text.split('=').next().unwrap_or(line_text);
            let declaration = declaration.trim_end_matches(';').trim();
            if let Some(name) = declaration.split_whitespace().last()
                && identifier(name)
            {
                members.push(name.to_string());
            }
        }
        at = member.end + 1;
    }
    Some((members, statics))
}

/// In Java and C#, a method that uses nothing of its object becomes `static`.
fn make_static(text: &str, line: &Range<usize>, language: &str) -> Option<QuickFix> {
    let (modifiers, name, open) = method_head(text, line)?;
    if modifiers.iter().any(|m| {
        matches!(
            *m,
            "static" | "abstract" | "override" | "virtual" | "default"
        )
    }) || annotations_above(text, line)
        .iter()
        .any(|a| a.starts_with("@Override"))
    {
        return None;
    }
    let content = &text[line.clone()];
    let start = line.start + indent_of(content).len();
    let class = enclosing_brace(text, start, language)?;
    let head = text[line_range(text, class)].trim();
    // The parameters of a generic class are not there for a static method.
    if !has_word(head, "class") || head.contains("new ") || head.contains('<') {
        return None;
    }
    let close = matching_close(text, open, language)?;
    let body = &text[open + 1..close];
    let (members, statics) = class_members(text, class, language)?;
    let uses_object = ["this", "super", "base"].iter().any(|w| has_word(body, w))
        || members.iter().any(|m| m != name && has_word(body, m))
        || has_word(body, name);
    // A call to a method of the parent class, which may need the object.
    const CALLS: [&str; 14] = [
        "if",
        "for",
        "while",
        "switch",
        "catch",
        "synchronized",
        "return",
        "nameof",
        "typeof",
        "sizeof",
        "default",
        "checked",
        "foreach",
        "using",
    ];
    let mut unknown_call = false;
    for line_text in body.lines() {
        let all = tokens(line_text, language);
        for (k, t) in all.iter().enumerate() {
            let word = of(line_text, t);
            let called = t.kind == Kind::Word
                && all.get(k + 1).is_some_and(|n| n.kind == Kind::Open('('))
                && (k == 0 || !matches!(of(line_text, &all[k - 1]), "." | "new" | "::"));
            if called && !CALLS.contains(&word) && !statics.iter().any(|s| s == word) {
                unknown_call = true;
            }
        }
    }
    if uses_object || unknown_call {
        return None;
    }
    // After the access modifiers.
    let mut at = start;
    for word in ["public ", "protected ", "private ", "internal "] {
        if text[at..].starts_with(word) {
            at += word.len();
        }
    }
    Some(fix(
        tr!("intention_make_static").to_string(),
        at..at,
        "static ".to_string(),
    ))
}

/// In Python, a function that returns no value gets `-> None`.
fn return_none(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let trimmed = content.trim();
    let head = trimmed.strip_prefix("async ").unwrap_or(trimmed);
    if !head.starts_with("def ") || !trimmed.ends_with("):") || trimmed.contains("->") {
        return None;
    }
    let body = py_block(text, line)?;
    let returns = text[body].lines().any(|l| {
        let l = l.trim();
        l.starts_with("return ")
            || l.starts_with("yield")
                && !l[5..].starts_with(|c: char| c.is_alphanumeric() || c == '_')
    });
    if returns {
        return None;
    }
    let at = line.start + content.trim_end().len() - 1;
    Some(fix(
        tr!("intention_return_none").to_string(),
        at..at,
        " -> None".to_string(),
    ))
}

/// In Python, `f = lambda a: a + 1` becomes `def f(a):` and `return a + 1`.
fn lambda_to_def(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let all = tokens(trimmed, "py");
    if all.len() < 5
        || all[0].kind != Kind::Word
        || of(trimmed, &all[1]) != "="
        || of(trimmed, &all[2]) != "lambda"
    {
        return None;
    }
    let name = of(trimmed, &all[0]);
    let mut depth = 0;
    let colon = all.iter().enumerate().skip(3).find_map(|(k, t)| {
        match t.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        (depth == 0 && of(trimmed, t) == ":").then_some(k)
    })?;
    let parameters = trimmed[all[2].range.end..all[colon].range.start].trim();
    let value = trimmed[all[colon].range.end..].trim();
    if !identifier(name) || value.is_empty() {
        return None;
    }
    Some(fix(
        tr!("intention_lambda_to_def").to_string(),
        line.start + indent.len()..line.end,
        format!("def {name}({parameters}):\n{indent}{INDENT}return {value}"),
    ))
}

/// In Python, `def f(a):` that only returns a value becomes `f = lambda a: …`.
fn def_to_lambda(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let rest = trimmed.strip_prefix("def ")?.strip_suffix("):")?;
    let (name, parameters) = rest.split_once('(')?;
    if !identifier(name) || trimmed.contains("->") {
        return None;
    }
    // No annotation: a lambda has none.
    let all = tokens(parameters, "py");
    let mut depth = 0;
    let annotated = all.iter().any(|t| {
        match t.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        depth == 0 && of(parameters, t) == ":"
    });
    if annotated
        || (line.start > 0
            && text[line_range(text, line.start - 1)]
                .trim()
                .starts_with('@'))
    {
        return None;
    }
    let body = py_block(text, line)?;
    let statement = text[body.clone()].trim();
    let value = statement.strip_prefix("return ")?.trim();
    if statement.contains('\n') || value.is_empty() {
        return None;
    }
    let parameters = parameters.trim();
    let space = if parameters.is_empty() { "" } else { " " };
    Some(fix(
        tr!("intention_def_to_lambda").to_string(),
        line.start + indent.len()..body.end,
        format!("{name} = lambda{space}{parameters}: {value}"),
    ))
}

/// The TypeScript type of a returned value whose type is plain.
fn ts_type(value: &str) -> Option<&'static str> {
    let number = value.strip_prefix('-').unwrap_or(value);
    let all = tokens(value, "ts");
    if matches!(value, "true" | "false") {
        Some("boolean")
    } else if all.len() == 1 && all[0].kind == Kind::Literal && value.starts_with(['"', '\'', '`'])
    {
        Some("string")
    } else if number.starts_with(|c: char| c.is_ascii_digit())
        && number
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_'))
        && !number.ends_with('n')
    {
        Some("number")
    } else {
        None
    }
}

/// In TypeScript, `function f() {` that returns numbers becomes `function f(): number {`, and
/// `function f(): T {` loses its return type.
fn return_type(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let Some(keyword) = content.find("function") else {
        return;
    };
    let before = content[..keyword].trim();
    if !matches!(
        before,
        "" | "export" | "async" | "export async" | "export default" | "export default async"
    ) || !content.trim_end().ends_with('{')
    {
        return;
    }
    let Some(paren) = content[keyword..].find('(').map(|p| keyword + p) else {
        return;
    };
    let Some(close) = matching_close(content, paren, "ts") else {
        return;
    };
    let brace = content.trim_end().len() - 1;
    if brace <= close {
        return;
    }
    let between = &content[close + 1..brace];
    if let Some(ty) = between.trim().strip_prefix(':') {
        if !ty.trim().is_empty() {
            found.push(fix(
                tr!("intention_remove_return_type").to_string(),
                line.start + close + 1..line.start + brace,
                " ".to_string(),
            ));
        }
        return;
    }
    if !between.trim().is_empty() {
        return;
    }
    let open = line.start + brace;
    let Some(end) = matching_close(text, open, "ts") else {
        return;
    };
    let body = &text[open + 1..end];
    if has_word(body, "function") || body.contains("=>") || has_word(body, "yield") {
        return;
    }
    let mut kinds = Vec::new();
    for (i, _) in body.match_indices("return") {
        let edge = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$');
        if edge(body[..i].chars().next_back()) || edge(body[i + 6..].chars().next()) {
            continue;
        }
        let rest = &body[i + 6..];
        let value = rest[..rest.find([';', '\n']).unwrap_or(rest.len())].trim();
        let kind = if value.is_empty() {
            "void"
        } else {
            let Some(kind) = ts_type(value) else {
                return;
            };
            kind
        };
        kinds.push(kind);
    }
    let ty = match kinds.first() {
        None => "void",
        Some(first) if kinds.iter().all(|k| k == first) => first,
        Some(_) => return,
    };
    let ty = if has_word(before, "async") {
        format!("Promise<{ty}>")
    } else {
        ty.to_string()
    };
    let at = line.start + close + 1;
    found.push(fix(
        tr!("intention_add_return_type").to_string(),
        at..at,
        format!(": {ty}"),
    ));
}

/// In TypeScript, a parameter without a type gets `: any`.
fn add_any(text: &str, line: &Range<usize>, column: usize) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let all = tokens(content, "ts");
    let k = all
        .iter()
        .position(|t| t.kind == Kind::Word && t.range.start <= column && column <= t.range.end)?;
    let name = of(content, &all[k]);
    if k == 0
        || !identifier(name)
        || !(all[k - 1].kind == Kind::Open('(') || of(content, &all[k - 1]) == ",")
    {
        return None;
    }
    let mut end = k;
    if all.get(k + 1).is_some_and(|t| of(content, t) == "?") {
        end = k + 1;
    }
    let next = all.get(end + 1)?;
    if !(next.kind == Kind::Close(')') || matches!(of(content, next), "," | "=")) {
        return None;
    }
    // The parameters of a function: `function f(a)`, `f(a) {`, `(a) =>`.
    let mut depth = 0;
    let open = (0..k).rev().find(|&j| {
        match all[j].kind {
            Kind::Close(_) => depth += 1,
            Kind::Open(_) if depth > 0 => depth -= 1,
            Kind::Open(_) => return true,
            _ => {}
        }
        false
    })?;
    if all[open].kind != Kind::Open('(') {
        return None;
    }
    let close = super::expressions::closing_token(&all, open)?;
    let after = all.get(close + 1).map(|t| of(content, t));
    let word = |j: usize| all[j].kind == Kind::Word;
    // `function f(a)`, `function (a)`.
    let declared = open >= 1 && of(content, &all[open - 1]) == "function"
        || open >= 2 && word(open - 1) && of(content, &all[open - 2]) == "function";
    // `f(a) {` of a class, after its modifiers.
    let method = open >= 1
        && word(open - 1)
        && !matches!(
            of(content, &all[open - 1]),
            "switch" | "for" | "while" | "with" | "catch" | "if"
        )
        && matches!(after, Some("{" | ":"))
        && (0..open - 1).all(|j| {
            matches!(
                of(content, &all[j]),
                "async"
                    | "static"
                    | "public"
                    | "private"
                    | "protected"
                    | "get"
                    | "set"
                    | "override"
            )
        });
    let function = declared || method || after == Some("=>");
    if !function {
        return None;
    }
    let at = line.start + all[end].range.end;
    Some(fix(
        tr!("intention_add_any").to_string(),
        at..at,
        ": any".to_string(),
    ))
}

/// `export function f` becomes `export default function f`, and back.
fn exports(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let at = line.start + indent_of(content).len();
    let Some(rest) = content.trim().strip_prefix("export ") else {
        return;
    };
    fn declaration(r: &str) -> Option<&str> {
        ["function ", "class ", "async function ", "abstract class "]
            .iter()
            .find_map(|k| r.strip_prefix(k))
            .map(|after| after.trim_start().trim_start_matches('*').trim_start())
    }
    if let Some(after) = rest.strip_prefix("default ") {
        // Only a declaration with a name can be exported by its name.
        let named = declaration(after)
            .is_some_and(|n| n.starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$'));
        if named {
            found.push(fix(
                tr!("intention_to_named_export").to_string(),
                at + 7..at + 15,
                String::new(),
            ));
        }
    } else if declaration(rest).is_some() && !text.contains("export default") {
        found.push(fix(
            tr!("intention_to_default_export").to_string(),
            at + 7..at + 7,
            "default ".to_string(),
        ));
    }
}

/// `name: function (a) {` in an object becomes `name(a) {`.
fn method_shorthand(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    if !content.trim_end().ends_with('{') {
        return None;
    }
    let all = tokens(content, "js");
    let key = all.first()?;
    if !matches!(key.kind, Kind::Word | Kind::Literal) || of(content, all.get(1)?) != ":" {
        return None;
    }
    let mut k = 2;
    let is_async = of(content, all.get(k)?) == "async";
    if is_async {
        k += 1;
    }
    if of(content, all.get(k)?) != "function" {
        return None;
    }
    k += 1;
    // A generator: `*name() {}` is another intention.
    if of(content, all.get(k)?) == "*" {
        return None;
    }
    if all.get(k)?.kind == Kind::Word {
        k += 1;
    }
    if all.get(k)?.kind != Kind::Open('(') {
        return None;
    }
    let async_ = if is_async { "async " } else { "" };
    Some(fix(
        tr!("intention_method_shorthand").to_string(),
        line.start + key.range.start..line.start + all[k].range.start,
        format!("{async_}{}", of(content, key)),
    ))
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/declarations_tests.rs"]
mod tests;
