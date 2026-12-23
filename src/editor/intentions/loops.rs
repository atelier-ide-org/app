//! The intentions on loops: `for…of` into `forEach` and back, a Java `for` over the elements
//! into one over the indexes, `range(len(a))` into `enumerate(a)` in Python, `indices` into
//! `withIndex()` in Kotlin, `while true` into `loop` in Rust.

use super::code::{element_name, has_word, identifier, of};
use super::declarations::reassigned;
use super::logic::first_inner;
use super::syntax::{Kind, indent_of, lowest_precedence, matching_close, py_block, tokens};
use super::{INDENT, fix, is_js, is_word};
use crate::languages::{QuickFix, TextEdit};
use std::ops::Range;

/// The intentions of this module for the caret at `column` of `line`.
pub(super) fn intentions(
    text: &str,
    line: &Range<usize>,
    _column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if is_js(language) {
        found.extend(for_of_to_for_each(text, line));
        found.extend(for_each_to_for_of(text, line));
    }
    match language {
        "java" => found.extend(indexed_loop(text, line)),
        "py" => found.extend(enumerate(text, line)),
        "kt" => found.extend(with_index(text, line)),
        "rs" => while_true(text, line, found),
        _ => {}
    }
}

/// Whether the tokens of `code` are a path: `a`, `a.b`, `this.items`.
fn simple_path(code: &str) -> bool {
    let all = tokens(code, "js");
    !all.is_empty()
        && all.len() % 2 == 1
        && all.iter().enumerate().all(|(k, t)| {
            if k % 2 == 0 {
                t.kind == Kind::Word
            } else {
                of(code, t) == "."
            }
        })
}

/// The `{` that ends the line and its `}`.
fn line_block(text: &str, line: &Range<usize>, language: &str) -> Option<(usize, usize)> {
    let content = &text[line.clone()];
    let open = line.start + content.trim_end().strip_suffix('{')?.len();
    Some((open, matching_close(text, open, language)?))
}

/// `for (const x of xs) {…}` becomes `xs.forEach((x) => {…});`.
fn for_of_to_for_each(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let inside = content
        .trim()
        .strip_prefix("for (")?
        .strip_suffix('{')?
        .trim_end()
        .strip_suffix(')')?;
    let (declaration, collection) = inside.split_once(" of ")?;
    let name = ["const ", "let ", "var "]
        .iter()
        .find_map(|k| declaration.trim().strip_prefix(k))?
        .trim();
    let collection = collection.trim();
    if name.is_empty() || collection.is_empty() {
        return None;
    }
    let (open, close) = line_block(text, line, "js")?;
    let body = &text[open + 1..close];
    // What would mean something else in a function.
    if ["break", "continue", "return", "await", "yield", "arguments"]
        .iter()
        .any(|w| has_word(body, w))
    {
        return None;
    }
    let all = tokens(collection, "js");
    let target = if lowest_precedence(collection, "js").is_some()
        || all.iter().any(|t| {
            matches!(t.kind, Kind::Stop)
                || of(collection, t) == "new"
                || of(collection, t) == "await"
        }) {
        format!("({collection})")
    } else {
        collection.to_string()
    };
    Some(QuickFix {
        title: tr!("intention_to_for_each_call").to_string(),
        edits: vec![
            TextEdit {
                range: close..close + 1,
                new_text: "});".to_string(),
            },
            TextEdit {
                range: line.start + indent.len()..open + 1,
                new_text: format!("{target}.forEach(({name}) => {{"),
            },
        ],
    })
}

/// `xs.forEach((x) => {…});` becomes `for (const x of xs) {…}`.
fn for_each_to_for_of(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let (collection, rest) = trimmed.split_once(".forEach(")?;
    let collection = collection.trim();
    let mut depth = 0;
    let statement = tokens(collection, "js").iter().any(|t| {
        match t.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        depth == 0 && t.kind == Kind::Stop
    });
    if collection.is_empty() || statement {
        return None;
    }
    let (parameter, function) = if let Some(head) = rest.strip_suffix("=> {") {
        let head = head.trim();
        let head = head
            .strip_prefix('(')
            .and_then(|h| h.strip_suffix(')'))
            .unwrap_or(head);
        (head.trim(), false)
    } else {
        let head = rest.strip_prefix("function")?.trim_start();
        let head = head
            .strip_prefix('(')?
            .strip_suffix('{')?
            .trim_end()
            .strip_suffix(')')?;
        (head.trim(), true)
    };
    // One parameter, without a type: not the index.
    let all = tokens(parameter, "js");
    let mut depth = 0;
    let top_comma = all.iter().any(|t| {
        match t.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        depth == 0 && matches!(of(parameter, t), "," | ":")
    });
    if parameter.is_empty() || top_comma || has_word(parameter, "async") {
        return None;
    }
    let (open, close) = line_block(text, line, "js")?;
    let after = &text[close + 1..];
    let end = if after.starts_with(");") {
        close + 3
    } else if after.starts_with(')') {
        close + 2
    } else {
        return None;
    };
    let body = &text[open + 1..close];
    // `return` goes on with the next element; `this` is another one in a function.
    if has_word(body, "return")
        || function && (has_word(body, "this") || has_word(body, "arguments"))
    {
        return None;
    }
    let keyword = if identifier(parameter) && reassigned(body, parameter, "js") {
        "let"
    } else {
        "const"
    };
    Some(QuickFix {
        title: tr!("intention_to_for_of").to_string(),
        edits: vec![
            TextEdit {
                range: close..end,
                new_text: "}".to_string(),
            },
            TextEdit {
                range: line.start + indent.len()..open + 1,
                new_text: format!("for ({keyword} {parameter} of {collection}) {{"),
            },
        ],
    })
}

/// Whether the Java variable `name` is an array (`Some(true)`) or a list (`Some(false)`), as its
/// declaration says.
fn array_or_list(text: &str, name: &str) -> Option<bool> {
    for line in text.lines() {
        for (i, _) in line.match_indices(name) {
            let after = line[i + name.len()..].chars().next();
            if after.is_some_and(is_word) || line[..i].chars().next_back().is_some_and(is_word) {
                continue;
            }
            let before = line[..i].trim_end();
            if before.ends_with("[]") || before.ends_with("...") {
                return Some(true);
            }
            if before.ends_with('>') && before.contains("List<") {
                return Some(false);
            }
        }
    }
    None
}

/// In Java, `for (T x : xs) {` becomes `for (int i = 0; i < xs.length; i++) {` and `T x = xs[i];`.
fn indexed_loop(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let inside = content
        .trim()
        .strip_prefix("for (")?
        .strip_suffix('{')?
        .trim_end()
        .strip_suffix(')')?;
    if inside.contains(';') {
        return None;
    }
    let (declaration, collection) = inside.split_once(" : ")?;
    let declaration = declaration.trim();
    let collection = collection.trim();
    let name = declaration.rsplit(' ').next()?;
    let kind = declaration[..declaration.len() - name.len()].trim();
    if !identifier(collection) || !identifier(name) || kind.is_empty() {
        return None;
    }
    let array = array_or_list(text, collection)?;
    let (open, close) = line_block(text, line, "java")?;
    let body = &text[open + 1..close];
    let index = ["i", "j", "k", "index"]
        .into_iter()
        .find(|n| !has_word(body, n) && *n != name && *n != collection)?;
    let inner = first_inner(text, open, close)
        .map(|(_, l)| indent_of(&text[l]).to_string())
        .filter(|i| i.len() > indent.len())
        .unwrap_or_else(|| format!("{indent}{INDENT}"));
    let (bound, access) = if array {
        (
            format!("{collection}.length"),
            format!("{collection}[{index}]"),
        )
    } else {
        (
            format!("{collection}.size()"),
            format!("{collection}.get({index})"),
        )
    };
    Some(fix(
        tr!("intention_to_indexed_loop").to_string(),
        line.start + indent.len()..open + 1,
        format!(
            "for (int {index} = 0; {index} < {bound}; {index}++) {{\n{inner}{kind} {name} = {access};"
        ),
    ))
}

/// `access` (`xs[i]`) becomes `element` in `body` where it is read, not where it is assigned:
/// the new body and how many were replaced.
fn replace_reads(body: &str, access: &str, element: &str) -> (String, usize) {
    const ASSIGNMENTS: [&str; 13] = [
        "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "//=", "**=", ">>=", "<<=", "@=",
    ];
    let mut out = String::new();
    let mut last = 0;
    let mut count = 0;
    for (i, _) in body.match_indices(access) {
        if i < last
            || body[..i]
                .chars()
                .next_back()
                .is_some_and(|c| is_word(c) || c == '.')
        {
            continue;
        }
        let rest = body[i + access.len()..].trim_start();
        let written = rest.starts_with('=') && !rest.starts_with("==")
            || ASSIGNMENTS.iter().any(|a| rest.starts_with(a));
        if written {
            continue;
        }
        out.push_str(&body[last..i]);
        out.push_str(element);
        last = i + access.len();
        count += 1;
    }
    out.push_str(&body[last..]);
    (out, count)
}

/// The name of the element of a loop over `collection`, that `body` does not use yet.
fn free_element(collection: &str, body: &str) -> Option<String> {
    let element = element_name(collection);
    if !has_word(body, &element) {
        return Some(element);
    }
    (!has_word(body, "element")).then(|| "element".to_string())
}

/// In Python, `for i in range(len(xs)):` becomes `for i, x in enumerate(xs):`, or `for x in xs:`
/// when the index has no other use.
fn enumerate(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let rest = content.trim().strip_prefix("for ")?.strip_suffix(':')?;
    let (index, iterable) = rest.split_once(" in ")?;
    let index = index.trim();
    let collection = iterable
        .trim()
        .strip_prefix("range(len(")?
        .strip_suffix("))")?
        .trim();
    if !identifier(index) || !simple_path(collection) {
        return None;
    }
    let body = py_block(text, line)?;
    let body_text = &text[body.clone()];
    let element = free_element(collection, body_text)?;
    let (replaced, count) = replace_reads(body_text, &format!("{collection}[{index}]"), &element);
    if count == 0 {
        return None;
    }
    let (title, head) = if has_word(&replaced, index) {
        (
            tr!("intention_enumerate"),
            format!("for {index}, {element} in enumerate({collection}):"),
        )
    } else {
        (
            tr!("intention_for_each"),
            format!("for {element} in {collection}:"),
        )
    };
    Some(fix(
        title.to_string(),
        line.start + indent.len()..body.end,
        format!("{head}\n{replaced}"),
    ))
}

/// In Kotlin, `for (i in xs.indices) {` becomes `for ((i, x) in xs.withIndex()) {`, or
/// `for (x in xs) {` when the index has no other use.
fn with_index(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let inside = content
        .trim()
        .strip_prefix("for (")?
        .strip_suffix('{')?
        .trim_end()
        .strip_suffix(')')?;
    let (index, range) = inside.split_once(" in ")?;
    let index = index.trim();
    let range = range.trim();
    let collection = range
        .strip_suffix(".indices")
        .or_else(|| range.strip_prefix("0 until ")?.strip_suffix(".size"))?
        .trim();
    if !identifier(index) || !simple_path(collection) {
        return None;
    }
    let (open, close) = line_block(text, line, "kt")?;
    let body = &text[open + 1..close];
    let element = free_element(collection, body)?;
    let (replaced, count) = replace_reads(body, &format!("{collection}[{index}]"), &element);
    if count == 0 {
        return None;
    }
    // `"$i"` of a Kotlin string uses it too.
    let template = format!("${index}");
    let in_template = replaced.match_indices(&template).any(|(i, _)| {
        !replaced[i + template.len()..]
            .chars()
            .next()
            .is_some_and(is_word)
    });
    let (title, head) = if has_word(&replaced, index) || in_template {
        (
            tr!("intention_with_index"),
            format!("for (({index}, {element}) in {collection}.withIndex()) {{"),
        )
    } else {
        (
            tr!("intention_for_each"),
            format!("for ({element} in {collection}) {{"),
        )
    };
    Some(fix(
        title.to_string(),
        line.start + indent.len()..close,
        format!("{head}{replaced}"),
    ))
}

/// In Rust, `while true {` becomes `loop {`.
fn while_true(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let Some(at) = content.find("while true") else {
        return;
    };
    let before = content[..at].trim();
    if content[at + "while true".len()..].trim() != "{"
        || !(before.is_empty() || before.starts_with('\'') && before.ends_with(':'))
    {
        return;
    }
    found.push(fix(
        tr!("intention_while_true_to_loop").to_string(),
        line.start + at..line.start + at + "while true".len(),
        "loop".to_string(),
    ));
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/loops_tests.rs"]
mod tests;
