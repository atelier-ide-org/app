//! The intentions on conditional code: a ternary into an `if` and back, a ternary inverted,
//! `??` and `?:` for a check of `null`, a chain of `if` into a `switch` (a `match` in Rust) and
//! back, an `else` or a `default` added, `if let` into a `match` and back, `is_some()` into
//! `if let`.

use super::code::{declared, has_word, of, variable_name};
use super::expressions::closing_token;
use super::logic::{block_lines, only_statement};
use super::syntax::{
    Kind, Token, dedent_after_first, if_around, if_from, in_parens, indent_after_first, indent_of,
    lowest_precedence, matching_close, negate, operands, py_if, scan_left, scan_right, shift,
    split_top, tokens, top_operators,
};
use super::{INDENT, fix, is_js, line_range};
use crate::languages::QuickFix;
use std::ops::Range;

/// The languages with `c ? a : b`.
fn has_ternary(language: &str) -> bool {
    is_js(language) || matches!(language, "java" | "cs" | "c" | "cpp" | "php")
}

/// The intentions of this module for the caret at `column` of `line`.
pub(super) fn intentions(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if has_ternary(language) {
        ternary_to_if(text, line, column, language, found);
        invert_ternary(text, line, column, language, found);
        if is_js(language) || language == "cs" {
            nullish(text, line, column, language, found);
        }
    }
    if has_ternary(language) || language == "kt" {
        if_to_ternary(text, line, language, found);
    }
    match language {
        "py" => {
            py_ternary_to_if(text, line, found);
            py_if_to_ternary(text, line, found);
        }
        "kt" => elvis(text, line, column, found),
        "rs" => {
            found.extend(to_match(text, line));
            found.extend(if_let_to_match(text, line));
            found.extend(match_to_if_let(text, line));
            is_some_to_if_let(text, line, found);
        }
        _ => {}
    }
    if is_js(language) || matches!(language, "java" | "cs") {
        found.extend(to_switch(text, line, language));
        found.extend(switch_to_if(text, line, language));
    }
    add_else(text, line, language, found);
    add_default(text, line, language, found);
}

/// Whether something ends an expression at the top level of `code`: `?`, `=`, `,`…
fn top_stop(code: &str, language: &str) -> bool {
    let mut depth = 0i32;
    tokens(code, language).iter().any(|t| {
        match t.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        depth == 0 && t.kind == Kind::Stop
    })
}

/// A condition without the parentheses that hold all of it.
fn bare(condition: &str, language: &str) -> String {
    let condition = condition.trim();
    if in_parens(condition, language) {
        condition[1..condition.len() - 1].trim().to_string()
    } else {
        condition.to_string()
    }
}

/// A ternary of a line, as token indexes: its first token, `?`, `:` and its last token.
struct Ternary {
    first: usize,
    question: usize,
    colon: usize,
    last: usize,
}

impl Ternary {
    fn parts<'a>(&self, content: &'a str, all: &[Token]) -> (&'a str, &'a str, &'a str) {
        (
            &content[all[self.first].range.start..all[self.question - 1].range.end],
            &content[all[self.question + 1].range.start..all[self.colon - 1].range.end],
            &content[all[self.colon + 1].range.start..all[self.last].range.end],
        )
    }

    fn range(&self, all: &[Token]) -> Range<usize> {
        all[self.first].range.start..all[self.last].range.end
    }
}

/// The ternary at the caret.
fn ternary_at(content: &str, all: &[Token], column: usize) -> Option<Ternary> {
    for (q, token) in all.iter().enumerate() {
        if token.kind != Kind::Stop || of(content, token) != "?" {
            continue;
        }
        let Some(first) = scan_left(all, q, |_| false) else {
            continue;
        };
        let mut depth = 0;
        let mut nested = 0;
        let mut colon = None;
        for (k, t) in all.iter().enumerate().skip(q + 1) {
            match t.kind {
                Kind::Open(_) => depth += 1,
                Kind::Close(_) if depth == 0 => break,
                Kind::Close(_) => depth -= 1,
                _ if depth == 0 => match of(content, t) {
                    "?" => nested += 1,
                    ":" if nested > 0 => nested -= 1,
                    ":" => {
                        colon = Some(k);
                        break;
                    }
                    ";" | "," | "=" => break,
                    _ => {}
                },
                _ => {}
            }
        }
        let Some(colon) = colon.filter(|&c| c > q + 1) else {
            continue;
        };
        let Some(last) = scan_right(all, colon, |_| false) else {
            continue;
        };
        // `a ? b : c ? d : e`: the last ternary is the one to change.
        if all.get(last + 1).is_some_and(|t| of(content, t) == "?") {
            continue;
        }
        if column < all[first].range.start || column > all[last].range.end {
            continue;
        }
        return Some(Ternary {
            first,
            question: q,
            colon,
            last,
        });
    }
    None
}

/// `return c ? a : b;` and `x = c ? a : b;` become an `if` with an `else`.
fn ternary_to_if(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let all = tokens(content, language);
    let Some(ternary) = ternary_at(content, &all, column) else {
        return;
    };
    let whole = ternary.range(&all);
    if content[whole.end..].trim() != ";" || whole.start < indent.len() {
        return;
    }
    let before = content[indent.len()..whole.start].trim_end();
    let (declaration, prefix) = if before == "return" {
        (None, "return ".to_string())
    } else if let Some(left) = before.strip_suffix('=') {
        let left = left.trim_end();
        if left.is_empty() || left.ends_with(|c: char| "=!<>+-*/%&|^?".contains(c)) {
            return;
        }
        match declared(left, language) {
            Some((name, declaration)) => (Some(declaration), format!("{name} = ")),
            None => {
                if left.contains(char::is_whitespace)
                    || tokens(left, language)
                        .iter()
                        .any(|t| matches!(t.kind, Kind::Stop | Kind::Op(_)))
                {
                    return;
                }
                (None, format!("{left} = "))
            }
        }
    } else {
        return;
    };
    let (condition, then, otherwise) = ternary.parts(content, &all);
    let condition = bare(condition, language);
    let mut out = String::new();
    if let Some(declaration) = declaration {
        out.push_str(&format!("{declaration};\n{indent}"));
    }
    out.push_str(&format!(
        "if ({condition}) {{\n{indent}{INDENT}{prefix}{};\n{indent}}} else {{\n{indent}{INDENT}{prefix}{};\n{indent}}}",
        then.trim(),
        otherwise.trim()
    ));
    found.push(fix(
        tr!("intention_ternary_to_if").to_string(),
        line.start + indent.len()..line.end,
        out,
    ));
}

/// `c ? a : b` becomes `!c ? b : a`.
fn invert_ternary(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let content = &text[line.clone()];
    let all = tokens(content, language);
    let Some(ternary) = ternary_at(content, &all, column) else {
        return;
    };
    let (condition, then, otherwise) = ternary.parts(content, &all);
    let range = ternary.range(&all);
    found.push(fix(
        tr!("intention_invert_ternary").to_string(),
        line.start + range.start..line.start + range.end,
        format!(
            "{} ? {} : {}",
            negate(condition, language),
            otherwise.trim(),
            then.trim()
        ),
    ));
}

/// The value a condition checks against `null`, and whether it checks that it is not null:
/// `a != null` gives `(a, true)`.
fn null_check(condition: &str, language: &str) -> Option<(String, bool)> {
    let condition = bare(condition, language);
    let all = tokens(&condition, language);
    let tops = top_operators(&all);
    let [k] = tops[..] else {
        return None;
    };
    let not = match all[k].kind {
        Kind::Op("!=") => true,
        Kind::Op("==") => false,
        _ => return None,
    };
    let (left, right) = operands(&all, k)?;
    let (left, right) = (condition[left].trim(), condition[right].trim());
    let null = |s: &str| s == "null" || (s == "undefined" && is_js(language));
    let value = if null(right) {
        left
    } else if null(left) {
        right
    } else {
        return None;
    };
    (!null(value)).then(|| (value.to_string(), not))
}

/// `a != null ? a : b` becomes `a ?? b`.
fn nullish(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let content = &text[line.clone()];
    let all = tokens(content, language);
    let Some(ternary) = ternary_at(content, &all, column) else {
        return;
    };
    let (condition, then, otherwise) = ternary.parts(content, &all);
    let Some((value, not)) = null_check(condition, language) else {
        return;
    };
    let (kept, fallback) = if not {
        (then.trim(), otherwise.trim())
    } else {
        (otherwise.trim(), then.trim())
    };
    if kept != value {
        return;
    }
    // `??` does not go with `||` and `&&` without parentheses.
    let fallback = if top_stop(fallback, language)
        || lowest_precedence(fallback, language).is_some_and(|p| p <= 2)
    {
        format!("({fallback})")
    } else {
        fallback.to_string()
    };
    let range = ternary.range(&all);
    found.push(fix(
        tr!("intention_nullish").to_string(),
        line.start + range.start..line.start + range.end,
        format!("{value} ?? {fallback}"),
    ));
}

/// In Kotlin, `if (a != null) a else b` becomes `a ?: b`.
fn elvis(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let all = tokens(content, "kt");
    for k in 0..all.len().saturating_sub(1) {
        if of(content, &all[k]) != "if" || all[k + 1].kind != Kind::Open('(') {
            continue;
        }
        let Some(close) = closing_token(&all, k + 1) else {
            continue;
        };
        let mut depth = 0;
        let otherwise = all.iter().enumerate().skip(close + 1).find_map(|(j, t)| {
            match t.kind {
                Kind::Open(_) => depth += 1,
                Kind::Close(_) => depth -= 1,
                _ => {}
            }
            (depth == 0 && of(content, t) == "else").then_some(j)
        });
        let Some(otherwise) = otherwise.filter(|&e| e > close + 1) else {
            continue;
        };
        let Some(last) = scan_right(&all, otherwise, |_| false) else {
            continue;
        };
        let range = all[k].range.start..all[last].range.end;
        if column < range.start || column > range.end {
            continue;
        }
        let condition = &content[all[k + 1].range.end..all[close].range.start];
        let then = content[all[close + 1].range.start..all[otherwise - 1].range.end].trim();
        let other = content[all[otherwise + 1].range.start..all[last].range.end].trim();
        if then.starts_with('{') || other.starts_with('{') || other.starts_with("if") {
            continue;
        }
        let Some((value, not)) = null_check(condition, "kt") else {
            continue;
        };
        let (kept, fallback) = if not { (then, other) } else { (other, then) };
        if kept != value {
            continue;
        }
        found.push(fix(
            tr!("intention_elvis").to_string(),
            line.start + range.start..line.start + range.end,
            format!("{value} ?: {fallback}"),
        ));
        return;
    }
}

/// A statement that returns or assigns a value: `return a;` gives `("return ", "a")`,
/// `x = a;` gives `("x = ", "a")`.
fn returns_or_assigns<'a>(statement: &'a str, language: &str) -> Option<(String, &'a str)> {
    if statement.contains('\n') {
        return None;
    }
    let body = if matches!(language, "kt" | "py") {
        statement
    } else {
        statement.strip_suffix(';')?
    };
    if body.contains(';') {
        return None;
    }
    if let Some(value) = body.strip_prefix("return ") {
        return Some(("return ".to_string(), value.trim()));
    }
    let all = tokens(body, language);
    let eq = all.iter().position(|t| t.kind == Kind::Stop)?;
    if of(body, &all[eq]) != "=" {
        return None;
    }
    let target = body[..all[eq].range.start].trim();
    if target.is_empty() || target.contains(char::is_whitespace) {
        return None;
    }
    Some((format!("{target} = "), body[all[eq].range.end..].trim()))
}

/// `if (c) { return a; } else { return b; }` becomes `return c ? a : b;`; in Kotlin
/// `return if (c) a else b`.
fn if_to_ternary(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let Some(st) = if_around(text, line, language) else {
        return;
    };
    let Some((_, open, close)) = st.otherwise.filter(|_| st.else_if.is_none()) else {
        return;
    };
    let then = only_statement(text, st.then_open, st.then_close);
    let other = only_statement(text, open, close);
    let (Some((prefix, first)), Some((other_prefix, second))) = (
        returns_or_assigns(then, language),
        returns_or_assigns(other, language),
    ) else {
        return;
    };
    if prefix != other_prefix || first.is_empty() || second.is_empty() {
        return;
    }
    let condition = &text[st.condition.clone()];
    let new_text = if language == "kt" {
        format!("{prefix}if ({condition}) {first} else {second}")
    } else {
        let wrap = |v: &str| {
            if top_stop(v, language) {
                format!("({v})")
            } else {
                v.to_string()
            }
        };
        format!(
            "{prefix}{} ? {} : {};",
            wrap(condition),
            wrap(first),
            wrap(second)
        )
    };
    found.push(fix(
        tr!("intention_if_to_ternary").to_string(),
        st.start..close + 1,
        new_text,
    ));
}

/// In Python, `x = a if c else b` becomes an `if` with an `else`.
fn py_ternary_to_if(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let Some((prefix, value)) = returns_or_assigns(content.trim(), "py") else {
        return;
    };
    let all = tokens(value, "py");
    let mut depth = 0;
    let mut at_top = Vec::new();
    for (k, t) in all.iter().enumerate() {
        match t.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            Kind::Stop if depth == 0 => at_top.push(k),
            _ => {}
        }
    }
    let [i, e] = at_top[..] else {
        return;
    };
    if of(value, &all[i]) != "if" || of(value, &all[e]) != "else" || i == 0 || e == i + 1 {
        return;
    }
    let Some(last) = all.len().checked_sub(1).filter(|&l| l > e) else {
        return;
    };
    let then = value[..all[i].range.start].trim();
    let condition = value[all[i].range.end..all[e].range.start].trim();
    let other = value[all[e].range.end..all[last].range.end].trim();
    found.push(fix(
        tr!("intention_ternary_to_if").to_string(),
        line.start + indent.len()..line.end,
        format!(
            "if {condition}:\n{indent}{INDENT}{prefix}{then}\n{indent}else:\n{indent}{INDENT}{prefix}{other}"
        ),
    ));
}

/// In Python, an `if` that returns or assigns in both branches becomes `x = a if c else b`.
fn py_if_to_ternary(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let Some(st) = py_if(text, line) else {
        return;
    };
    let Some((_, block)) = &st.otherwise else {
        return;
    };
    let (Some((prefix, first)), Some((other_prefix, second))) = (
        returns_or_assigns(text[st.body.clone()].trim(), "py"),
        returns_or_assigns(text[block.clone()].trim(), "py"),
    ) else {
        return;
    };
    if prefix != other_prefix || first.is_empty() || second.is_empty() {
        return;
    }
    let wrap = |v: &str| {
        if top_stop(v, "py") {
            format!("({v})")
        } else {
            v.to_string()
        }
    };
    found.push(fix(
        tr!("intention_if_to_ternary").to_string(),
        st.start..block.end,
        format!(
            "{prefix}{} if {} else {}",
            wrap(first),
            wrap(&text[st.condition.clone()]),
            wrap(second)
        ),
    ));
}

/// Whether `value` can be the label of a `case` (a pattern of `match` in Rust).
fn case_value(value: &str, language: &str) -> bool {
    let value = value.strip_prefix('-').unwrap_or(value);
    let all = tokens(value, language);
    let literal = all.len() == 1 && all[0].kind == Kind::Literal;
    let path = all.first().is_some_and(|t| t.kind == Kind::Word)
        && all.len() % 2 == 1
        && all.iter().enumerate().all(|(k, t)| {
            if k % 2 == 0 {
                t.kind == Kind::Word
            } else {
                matches!(of(value, t), "." | "::")
            }
        });
    match language {
        // A constant of Java is in capitals.
        "java" => {
            literal
                || all.len() == 1
                    && path
                    && value
                        .chars()
                        .all(|c| c.is_uppercase() || c == '_' || c.is_ascii_digit())
        }
        // A pattern: a number, a character, `true`, or a path with `::`; a `&str` and a
        // `String` do not match the same patterns.
        "rs" => {
            literal && !value.starts_with(['"', 'r', 'b'])
                || matches!(value, "true" | "false")
                || path && value.contains("::")
        }
        _ => literal || path,
    }
}

/// The labels of a condition `x == 1 || x == 2`, the value compared going in `subject`.
fn case_labels(
    condition: &str,
    language: &str,
    subject: &mut Option<String>,
) -> Option<Vec<String>> {
    let condition = bare(condition, language);
    let all = tokens(&condition, language);
    if all.is_empty() {
        return None;
    }
    let mut labels = Vec::new();
    for part in split_top(&all, 0, all.len() - 1, "||") {
        let part = condition[part].trim();
        let part = bare(part, language);
        let (left, right) = if let Some((left, rest)) = part.split_once(".equals(")
            && language == "java"
        {
            (
                left.trim().to_string(),
                rest.strip_suffix(')')?.trim().to_string(),
            )
        } else {
            let inner = tokens(&part, language);
            let tops = top_operators(&inner);
            let [k] = tops[..] else {
                return None;
            };
            let equal = match inner[k].kind {
                Kind::Op("===") => true,
                Kind::Op("==") => !is_js(language),
                _ => false,
            };
            if !equal {
                return None;
            }
            let (l, r) = operands(&inner, k)?;
            (part[l].trim().to_string(), part[r].trim().to_string())
        };
        let (value, label) = if case_value(&right, language) && !case_value(&left, language) {
            (left, right)
        } else if case_value(&left, language) && !case_value(&right, language) {
            (right, left)
        } else if case_value(&right, language) {
            // Two names: the first is the value, as in `x == FIRST`.
            (left, right)
        } else {
            return None;
        };
        // A name or a field, read once by the `switch`.
        let read = tokens(&value, language);
        if read.is_empty()
            || !read
                .iter()
                .all(|t| t.kind == Kind::Word || matches!(of(&value, t), "." | "::"))
        {
            return None;
        }
        match subject {
            Some(s) if *s != value => return None,
            Some(_) => {}
            None => *subject = Some(value),
        }
        labels.push(label);
    }
    Some(labels)
}

/// The branches of a chain of `if`: their condition and block, the block of the last `else`,
/// and the end of the chain.
type Chain = (
    Vec<(Range<usize>, usize, usize)>,
    Option<(usize, usize)>,
    usize,
);

/// The chain `if … else if … else …` that starts at `start`.
fn chain(text: &str, start: usize, language: &str) -> Option<Chain> {
    let mut branches = Vec::new();
    let mut at = start;
    loop {
        let st = if_from(text, at, language)?;
        branches.push((st.condition.clone(), st.then_open, st.then_close));
        if let Some((_, open, close)) = st.otherwise {
            return Some((branches, Some((open, close)), close + 1));
        }
        match st.else_if {
            Some(next) => at = next,
            None => return Some((branches, None, st.then_close + 1)),
        }
    }
}

/// The lines of a block one level deeper, or `None` when its `}` is not alone on its line.
fn deeper(text: &str, open: usize, close: usize) -> Option<String> {
    let lines = block_lines(text, open, close)?;
    Some(if lines.trim().is_empty() {
        String::new()
    } else {
        indent_after_first(lines, INDENT)
    })
}

/// Whether the last statement of a block leaves it: `return`, `throw`, `continue`.
fn jumps(lines: &str) -> bool {
    lines
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .is_some_and(|l| {
            let l = l.trim();
            l.starts_with("return") || l.starts_with("throw ") || l.starts_with("continue")
        })
}

/// `if (x == 1) {…} else if (x == 2) {…} else {…}` becomes a `switch`.
fn to_switch(text: &str, line: &Range<usize>, language: &str) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    if !content.trim_start().starts_with("if") {
        return None;
    }
    let start = line.start + indent.len();
    let (branches, otherwise, end) = chain(text, start, language)?;
    if branches.len() < 2 {
        return None;
    }
    let mut subject = None;
    let mut out = String::new();
    let mut sections = Vec::new();
    for (condition, open, close) in &branches {
        let labels = case_labels(&text[condition.clone()], language, &mut subject)?;
        sections.push((labels, *open, *close));
    }
    let section = |out: &mut String, open: usize, close: usize| -> Option<()> {
        let lines = block_lines(text, open, close)?;
        // A `break` would leave the `switch` and not the loop around.
        if has_word(lines, "break") {
            return None;
        }
        out.push_str(&deeper(text, open, close)?);
        if !jumps(lines) {
            out.push_str(&format!("\n{indent}{INDENT}{INDENT}break;"));
        }
        Some(())
    };
    for (labels, open, close) in sections {
        for label in labels {
            out.push_str(&format!("\n{indent}{INDENT}case {label}:"));
        }
        section(&mut out, open, close)?;
    }
    if let Some((open, close)) = otherwise {
        out.push_str(&format!("\n{indent}{INDENT}default:"));
        section(&mut out, open, close)?;
    }
    let subject = subject?;
    Some(fix(
        tr!("intention_to_switch").to_string(),
        start..end,
        format!("switch ({subject}) {{{out}\n{indent}}}"),
    ))
}

/// In Rust, `if x == 1 {…} else if x == 2 {…} else {…}` becomes a `match`.
fn to_match(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    if !content.trim_start().starts_with("if ") {
        return None;
    }
    let start = line.start + indent.len();
    let (branches, otherwise, end) = chain(text, start, "rs")?;
    if branches.len() < 2 {
        return None;
    }
    let mut subject = None;
    let mut out = String::new();
    for (condition, open, close) in &branches {
        let labels = case_labels(&text[condition.clone()], "rs", &mut subject)?;
        let body = deeper(text, *open, *close)?;
        out.push_str(&format!(
            "\n{indent}{INDENT}{} => {{{body}\n{indent}{INDENT}}}",
            labels.join(" | ")
        ));
    }
    match otherwise {
        Some((open, close)) => {
            let body = deeper(text, open, close)?;
            out.push_str(&format!(
                "\n{indent}{INDENT}_ => {{{body}\n{indent}{INDENT}}}"
            ));
        }
        None => out.push_str(&format!("\n{indent}{INDENT}_ => {{}}")),
    }
    let subject = subject?;
    Some(fix(
        tr!("intention_to_match").to_string(),
        start..end,
        format!("match {subject} {{{out}\n{indent}}}"),
    ))
}

/// A `switch` whose cases end with `break` becomes a chain of `if`.
fn switch_to_if(text: &str, line: &Range<usize>, language: &str) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let head = trimmed.strip_prefix("switch")?.trim_start();
    if !head.starts_with('(') || !head.ends_with('{') {
        return None;
    }
    let paren = line.start + content.find("switch")? + "switch".len();
    let paren = paren + text[paren..].find('(')?;
    let paren_close = matching_close(text, paren, language)?;
    let subject = text[paren + 1..paren_close].trim();
    let open = line.start + content.rfind('{')?;
    if !text[paren_close + 1..open].trim().is_empty() || subject.is_empty() {
        return None;
    }
    let close = matching_close(text, open, language)?;
    let inner = &text[open + 1..close];
    let lines: Vec<&str> = inner.split('\n').collect();
    if lines.len() < 3 || !lines[0].trim().is_empty() || !lines[lines.len() - 1].trim().is_empty() {
        return None;
    }
    let body_lines = &lines[1..lines.len() - 1];
    let label_indent = indent_of(body_lines.iter().find(|l| !l.trim().is_empty())?);
    // (labels, default, lines)
    let mut sections: Vec<(Vec<String>, bool, Vec<&str>)> = Vec::new();
    for &l in body_lines {
        if l.trim().is_empty() {
            if let Some(last) = sections.last_mut() {
                last.2.push(l);
            }
            continue;
        }
        let own = indent_of(l);
        if own == label_indent {
            let t = l.trim();
            let (label, default) = if t == "default:" {
                (None, true)
            } else {
                let value = t.strip_prefix("case ")?.strip_suffix(':')?.trim();
                if value.contains("->") || value.is_empty() {
                    return None;
                }
                (Some(value.to_string()), false)
            };
            let fresh = sections
                .last()
                .is_none_or(|s| s.2.iter().any(|l| !l.trim().is_empty()));
            if fresh {
                sections.push((Vec::new(), false, Vec::new()));
            }
            let current = sections.last_mut()?;
            current.0.extend(label);
            current.1 |= default;
        } else if own.len() > label_indent.len() && own.starts_with(label_indent) {
            sections.last_mut()?.2.push(l);
        } else {
            return None;
        }
    }
    let by = shift(indent, label_indent);
    let count = sections.len();
    let mut out = String::new();
    for (n, (labels, default, mut body)) in sections.into_iter().enumerate() {
        while body.last().is_some_and(|l| l.trim().is_empty()) {
            body.pop();
        }
        if body.last().is_some_and(|l| l.trim() == "break;") {
            body.pop();
        } else if !jumps(&body.join("\n")) && n + 1 < count {
            // It goes on into the next case.
            return None;
        }
        if body.iter().any(|l| has_word(l, "break"))
            || default && (n + 1 < count || !labels.is_empty())
        {
            return None;
        }
        let lines: String = body
            .iter()
            .map(|l| {
                format!(
                    "\n{}",
                    l.strip_prefix(by.as_str()).unwrap_or(l.trim_start())
                )
            })
            .collect();
        if default {
            if !lines.is_empty() {
                out.push_str(&format!(" else {{{lines}\n{indent}}}"));
            }
            continue;
        }
        let condition = labels
            .iter()
            .map(|label| match language {
                "java" if label.starts_with('"') => format!("{subject}.equals({label})"),
                _ if is_js(language) => format!("{subject} === {label}"),
                _ => format!("{subject} == {label}"),
            })
            .collect::<Vec<_>>()
            .join(" || ");
        let keyword = if n == 0 { "if" } else { " else if" };
        out.push_str(&format!("{keyword} ({condition}) {{{lines}\n{indent}}}"));
    }
    if out.is_empty() || out.starts_with(' ') {
        return None;
    }
    Some(fix(
        tr!("intention_switch_to_if").to_string(),
        line.start + indent.len()..close + 1,
        out,
    ))
}

/// An `if` without an `else` (at the end of its chain) gets one.
fn add_else(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    if language == "py" {
        let Some(st) = py_if(text, line) else {
            return;
        };
        if st.otherwise.is_some() {
            return;
        }
        if st.body.end < text.len() {
            let next = line_range(text, st.body.end + 1);
            let next_content = &text[next];
            let t = next_content.trim_start();
            if indent_of(next_content) == indent && (t.starts_with("elif") || t.starts_with("else"))
            {
                return;
            }
        }
        found.push(fix(
            tr!("intention_add_else").to_string(),
            st.body.end..st.body.end,
            format!("\n{indent}else:\n{indent}{INDENT}pass"),
        ));
        return;
    }
    if !content.trim_start().starts_with("if") {
        return;
    }
    let Some((_, otherwise, end)) = chain(text, line.start + indent.len(), language) else {
        return;
    };
    if otherwise.is_some() {
        return;
    }
    found.push(fix(
        tr!("intention_add_else").to_string(),
        end..end,
        format!(" else {{\n{indent}}}"),
    ));
}

/// A `switch` without a `default` gets one.
fn add_default(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    if !is_js(language) && !matches!(language, "java" | "cs" | "c" | "cpp" | "go" | "php") {
        return;
    }
    let content = &text[line.clone()];
    let trimmed = content.trim();
    if !trimmed.starts_with("switch") || !trimmed.ends_with('{') {
        return;
    }
    let open = line.start + content.rfind('{').expect("a brace");
    let Some(close) = matching_close(text, open, language) else {
        return;
    };
    let last = line_range(text, close);
    if !text[last.start..close].trim().is_empty() || last.start <= open {
        return;
    }
    let inner = &text[open + 1..last.start];
    let Some(first) = inner.lines().find(|l| !l.trim().is_empty()) else {
        return;
    };
    if !first.trim_start().starts_with("case ") {
        return;
    }
    let has_default = inner.lines().any(|l| {
        let t = l.trim_start();
        t.strip_prefix("default")
            .is_some_and(|r| r.starts_with([':', ' ', '-']))
    });
    if has_default {
        return;
    }
    let label = indent_of(first);
    let new_text = if first.contains("->") {
        format!("{label}default -> {{}}\n")
    } else if language == "go" {
        format!("{label}default:\n")
    } else {
        format!("{label}default:\n{label}{INDENT}break;\n")
    };
    found.push(fix(
        tr!("intention_add_default").to_string(),
        last.start..last.start,
        new_text,
    ));
}

/// In Rust, `if let P = e {…} else {…}` becomes `match e { P => {…} _ => {…} }`.
fn if_let_to_match(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let head = trimmed.strip_prefix("if let ")?.strip_suffix('{')?;
    let all = tokens(head, "rs");
    let eq = all
        .iter()
        .position(|t| t.kind == Kind::Stop && of(head, t) == "=")?;
    let pattern = head[..all[eq].range.start].trim();
    let value = head[all[eq].range.end..].trim();
    if pattern.is_empty() || value.is_empty() || has_word(value, "let") || value.contains("&&") {
        return None;
    }
    let start = line.start + indent.len();
    let open = line.start + content.trim_end().len() - 1;
    let close = matching_close(text, open, "rs")?;
    let then = deeper(text, open, close)?;
    let after = &text[close + 1..];
    let rest = after.trim_start();
    let (otherwise, end) = match rest.strip_prefix("else") {
        Some(tail) if tail.trim_start().starts_with('{') => {
            let else_open =
                close + 1 + (after.len() - rest.len()) + 4 + (tail.len() - tail.trim_start().len());
            let else_close = matching_close(text, else_open, "rs")?;
            (Some(deeper(text, else_open, else_close)?), else_close + 1)
        }
        Some(tail) if tail.trim_start().starts_with("if") => return None,
        _ => (None, close + 1),
    };
    let other = match otherwise {
        Some(body) => format!("_ => {{{body}\n{indent}{INDENT}}}"),
        None => "_ => {}".to_string(),
    };
    Some(fix(
        tr!("intention_if_let_to_match").to_string(),
        start..end,
        format!(
            "match {value} {{\n{indent}{INDENT}{pattern} => {{{then}\n{indent}{INDENT}}}\n{indent}{INDENT}{other}\n{indent}}}"
        ),
    ))
}

/// An arm of a `match`: its pattern and its body, a block (`{` and `}`) or an expression.
enum Arm<'a> {
    Block(usize, usize),
    Expression(&'a str),
}

/// In Rust, a `match` of two arms, the second one `_`, becomes `if let`.
fn match_to_if_let(text: &str, line: &Range<usize>) -> Option<QuickFix> {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    // The statement, or the value of a `let` or a `return`.
    let at = content.find("match ")?;
    let before = content[..at].trim();
    if !(before.is_empty() || before.ends_with('=') || before == "return") {
        return None;
    }
    let subject = content[at..]
        .trim_end()
        .strip_prefix("match ")?
        .strip_suffix('{')?
        .trim();
    if subject.is_empty() {
        return None;
    }
    let start = line.start + at;
    let open = line.start + content.trim_end().len() - 1;
    let close = matching_close(text, open, "rs")?;
    let mut arms: Vec<(&str, Arm, &str)> = Vec::new();
    let mut at = open + 1;
    loop {
        let rest = &text[at..close];
        let lead = rest.len() - rest.trim_start().len();
        if lead == rest.len() {
            break;
        }
        at += lead;
        let arm_line = line_range(text, at);
        let arm = &text[at..arm_line.end.min(close)];
        let all = tokens(arm, "rs");
        let arrow = all.iter().position(|t| of(arm, t) == "=>")?;
        let pattern = arm[..all[arrow].range.start].trim();
        if pattern.is_empty() || has_word(pattern, "if") {
            return None;
        }
        let body = arm[all[arrow].range.end..].trim();
        if body == "{" {
            let block_open = at + arm.rfind('{')?;
            let block_close = matching_close(text, block_open, "rs")?;
            arms.push((
                pattern,
                Arm::Block(block_open, block_close),
                indent_of(&text[arm_line.clone()]),
            ));
            at = block_close + 1;
            if text[at..].starts_with(',') {
                at += 1;
            }
        } else {
            let body = body.strip_suffix(',').unwrap_or(body).trim();
            if body.is_empty() {
                return None;
            }
            arms.push((
                pattern,
                Arm::Expression(body),
                indent_of(&text[arm_line.clone()]),
            ));
            at = arm_line.end.min(close);
        }
    }
    let [(pattern, then, arm_indent), ("_", other, _)] = &arms[..] else {
        return None;
    };
    if *pattern == "_" {
        return None;
    }
    let by = shift(indent, arm_indent);
    let body = |arm: &Arm| -> Option<String> {
        Some(match arm {
            Arm::Block(open, close) => {
                let lines = block_lines(text, *open, *close)?;
                if lines.trim().is_empty() {
                    String::new()
                } else {
                    dedent_after_first(lines, &by)
                }
            }
            Arm::Expression("()" | "{}") => String::new(),
            Arm::Expression(e) => format!("\n{indent}{INDENT}{e}"),
        })
    };
    let then = body(then)?;
    let other = body(other)?;
    let mut out = format!("if let {pattern} = {subject} {{{then}\n{indent}}}");
    if !other.is_empty() {
        out.push_str(&format!(" else {{{other}\n{indent}}}"));
    }
    Some(fix(
        tr!("intention_match_to_if_let").to_string(),
        start..close + 1,
        out,
    ))
}

/// In Rust, `if x.is_some() {` becomes `if let Some(x) = &x {`.
fn is_some_to_if_let(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let trimmed = content.trim();
    let Some(condition) = trimmed
        .strip_prefix("if ")
        .and_then(|r| r.strip_suffix('{'))
        .map(str::trim)
    else {
        return;
    };
    for (method, variant) in [(".is_some()", "Some"), (".is_ok()", "Ok")] {
        let Some(value) = condition.strip_suffix(method) else {
            continue;
        };
        let all = tokens(value, "rs");
        if value.is_empty()
            || all.first().is_none_or(|t| t.kind != Kind::Word)
            || lowest_precedence(value, "rs").is_some()
            || top_stop(value, "rs")
        {
            return;
        }
        let call = value.ends_with(')');
        let name = if call {
            variable_name(value, "rs")
        } else {
            let last = value.rsplit(['.', ':']).next().unwrap_or(value);
            if last == "self" || !super::code::identifier(last) {
                "value".to_string()
            } else {
                last.to_string()
            }
        };
        // The name may not hide a variable the block uses.
        let block = line.start + content.trim_end().len() - 1;
        let body = matching_close(text, block, "rs").map_or("", |close| &text[block..close]);
        let name =
            ["value", "inner"]
                .into_iter()
                .map(str::to_string)
                .fold(name, |chosen, other| {
                    if has_word(body, &chosen) {
                        other
                    } else {
                        chosen
                    }
                });
        if has_word(body, &name) {
            return;
        }
        let read = if call {
            value.to_string()
        } else {
            format!("&{value}")
        };
        let at = line.start + content.find(condition).expect("the condition");
        found.push(fix(
            tr!("intention_is_some_to_if_let").to_string(),
            at..at + condition.len(),
            format!("let {variant}({name}) = {read}"),
        ));
        return;
    }
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/conditionals_tests.rs"]
mod tests;
