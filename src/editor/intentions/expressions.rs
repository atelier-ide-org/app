//! The intentions on expressions: `!!a` and `a == true` simplified, `a && a.b` into `a?.b`,
//! `== None` into `is None` and `len(a) == 0` into `not a` in Python, `a.equals(b)` flipped or
//! into `Objects.equals(a, b)` in Java, redundant parentheses taken off.

use super::code::of;
use super::syntax::{Kind, Token, lowest_precedence, matching_close, negate, operands, tokens};
use super::{fix, is_js, line_range};
use crate::languages::{QuickFix, TextEdit};
use std::ops::Range;

/// The intentions of this module for the caret at `column` of `line`.
pub(super) fn intentions(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if language.is_empty() {
        return;
    }
    let content = &text[line.clone()];
    let all = tokens(content, language);
    let at = line.start;
    // Where `!` takes a boolean, and `a == true` has no nullable `a`.
    if matches!(language, "java" | "rs" | "go" | "kt" | "cs") {
        double_negation(content, &all, at, column, language, found);
    }
    if matches!(language, "java" | "rs" | "go") {
        boolean_comparison(content, &all, at, column, language, found);
    }
    if is_js(language) {
        optional_chaining(content, &all, at, column, found);
    }
    if language == "py" {
        none_comparison(content, &all, at, column, found);
        empty_length(content, &all, at, column, found);
    }
    if language == "java" {
        equals(text, content, &all, at, column, found);
    }
    redundant_parens(content, &all, at, column, language, found);
}

/// The token whose range holds the caret.
fn token_under(tokens: &[Token], column: usize) -> Option<usize> {
    tokens
        .iter()
        .position(|t| t.range.start <= column && column <= t.range.end)
}

/// The token that closes the bracket token `open`.
pub(super) fn closing_token(tokens: &[Token], open: usize) -> Option<usize> {
    let mut depth = 0;
    for (k, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => {
                depth -= 1;
                if depth == 0 {
                    return Some(k);
                }
            }
            _ => {}
        }
    }
    None
}

/// `!!a` and `!(!a)` become `a`, in the languages whose `!` takes a boolean.
fn double_negation(
    content: &str,
    all: &[Token],
    at: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    for k in 0..all.len().saturating_sub(2) {
        if of(content, &all[k]) != "!" {
            continue;
        }
        // `a!!` of Kotlin says the value is not null.
        if k > 0 && matches!(all[k - 1].kind, Kind::Word | Kind::Literal | Kind::Close(_)) {
            continue;
        }
        let next = &all[k + 1];
        let (range, new_text) = if of(content, next) == "!" && next.range.start == all[k].range.end
        {
            if !matches!(all[k + 2].kind, Kind::Word | Kind::Literal | Kind::Open(_)) {
                continue;
            }
            (all[k].range.start..next.range.end, String::new())
        } else if next.kind == Kind::Open('(') && of(content, &all[k + 2]) == "!" {
            let Some(close) = matching_close(content, next.range.start, language) else {
                continue;
            };
            let inner = content[all[k + 2].range.end..close].trim();
            if inner.is_empty() || lowest_precedence(inner, language).is_some() {
                continue;
            }
            let inner_tokens = tokens(inner, language);
            if inner_tokens.iter().any(|t| t.kind == Kind::Stop) {
                continue;
            }
            (all[k].range.start..close + 1, inner.to_string())
        } else {
            continue;
        };
        if column < all[k].range.start || column > range.end {
            continue;
        }
        found.push(fix(
            tr!("intention_double_negation").to_string(),
            at + range.start..at + range.end,
            new_text,
        ));
        return;
    }
}

/// `a == true` becomes `a`, `a != true` and `a == false` become `!a`.
fn boolean_comparison(
    content: &str,
    all: &[Token],
    at: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    for (k, token) in all.iter().enumerate() {
        let Kind::Op(op @ ("==" | "!=")) = token.kind else {
            continue;
        };
        let Some((left, right)) = operands(all, k) else {
            continue;
        };
        if column < left.start || column > right.end {
            continue;
        }
        let (value, other) = match (content[left.clone()].trim(), content[right.clone()].trim()) {
            (l @ ("true" | "false"), r) => (l == "true", r),
            (l, r @ ("true" | "false")) => (r == "true", l),
            _ => continue,
        };
        if matches!(other, "true" | "false") {
            continue;
        }
        let keep = (op == "==") == value;
        let new_text = if keep {
            other.to_string()
        } else {
            negate(other, language)
        };
        found.push(fix(
            tr!("intention_simplify_boolean").to_string(),
            at + left.start..at + right.end,
            new_text,
        ));
        return;
    }
}

/// Whether the tokens are a path: `a`, `a.b`, `a?.b.c`.
fn path(content: &str, all: &[Token]) -> bool {
    all.first().is_some_and(|t| t.kind == Kind::Word)
        && all.iter().enumerate().all(|(k, t)| {
            if k % 2 == 0 {
                t.kind == Kind::Word
            } else {
                matches!(of(content, t), "." | "?.")
            }
        })
        && all.len() % 2 == 1
}

/// `a && a.b` becomes `a?.b`, `a?.b && a.b.c` becomes `a?.b?.c`.
fn optional_chaining(
    content: &str,
    all: &[Token],
    at: usize,
    column: usize,
    found: &mut Vec<QuickFix>,
) {
    let Some(k) = token_under(all, column).filter(|&k| all[k].kind == Kind::Op("&&")) else {
        return;
    };
    let Some((left, right)) = operands(all, k) else {
        return;
    };
    let guard = content[left.clone()].trim();
    let value = content[right.clone()].trim();
    if !path(guard, &tokens(guard, "js")) {
        return;
    }
    let plain = guard.replace("?.", ".");
    let Some(rest) = value.strip_prefix(plain.as_str()) else {
        return;
    };
    if !rest.starts_with('.')
        || !rest[1..].starts_with(|c: char| c.is_alphabetic() || c == '_' || c == '$')
    {
        return;
    }
    found.push(fix(
        tr!("intention_optional_chaining").to_string(),
        at + left.start..at + right.end,
        format!("{guard}?{rest}"),
    ));
}

/// In Python, `a == None` becomes `a is None`, `a != None` becomes `a is not None`.
fn none_comparison(
    content: &str,
    all: &[Token],
    at: usize,
    column: usize,
    found: &mut Vec<QuickFix>,
) {
    for (k, token) in all.iter().enumerate() {
        let Kind::Op(op @ ("==" | "!=")) = token.kind else {
            continue;
        };
        let Some((left, right)) = operands(all, k) else {
            continue;
        };
        if column < left.start || column > right.end {
            continue;
        }
        if content[left].trim() != "None" && content[right].trim() != "None" {
            continue;
        }
        let new_text = if op == "==" { "is" } else { "is not" };
        found.push(fix(
            format!(
                "{} '{op}' {} '{new_text}'",
                tr!("intention_replace"),
                tr!("intention_with")
            ),
            at + token.range.start..at + token.range.end,
            new_text.to_string(),
        ));
        return;
    }
}

/// In Python, `len(a) == 0` becomes `not a`, and `len(a) > 0` the condition of an `if` becomes `a`.
fn empty_length(content: &str, all: &[Token], at: usize, column: usize, found: &mut Vec<QuickFix>) {
    for (k, token) in all.iter().enumerate() {
        let Kind::Op(op @ ("==" | "!=" | ">")) = token.kind else {
            continue;
        };
        let Some((left, right)) = operands(all, k) else {
            continue;
        };
        if column < left.start || column > right.end || content[right.clone()].trim() != "0" {
            continue;
        }
        let call = content[left.clone()].trim();
        let Some(inner) = call.strip_prefix("len(").and_then(|c| c.strip_suffix(')')) else {
            continue;
        };
        if matching_close(call, 3, "py") != Some(call.len() - 1) || inner.trim().is_empty() {
            continue;
        }
        let inner = inner.trim();
        let new_text = if op == "==" {
            // `not` binds more than `and` and `or`.
            if lowest_precedence(inner, "py").is_some_and(|p| p <= 2) {
                format!("not ({inner})")
            } else {
                format!("not {inner}")
            }
        } else {
            // The value itself is only the same as a condition.
            let trimmed = content.trim();
            let whole = ["if ", "elif ", "while "].iter().any(|k| {
                trimmed
                    .strip_prefix(k)
                    .and_then(|r| r.strip_suffix(':'))
                    .is_some_and(|c| c.trim() == content[left.start..right.end].trim())
            });
            if !whole {
                continue;
            }
            inner.to_string()
        };
        found.push(fix(
            tr!("intention_empty_check").to_string(),
            at + left.start..at + right.end,
            new_text,
        ));
        return;
    }
}

/// The first token of the chain `a.b().c` that ends with token `last`.
fn chain_start(content: &str, all: &[Token], last: usize) -> Option<usize> {
    let mut k = last;
    loop {
        match all[k].kind {
            Kind::Close(_) => {
                // Back to its opening bracket, then the name called.
                let mut depth = 0;
                let open = (0..=k).rev().find(|&j| {
                    match all[j].kind {
                        Kind::Close(_) => depth += 1,
                        Kind::Open(_) => depth -= 1,
                        _ => {}
                    }
                    depth == 0
                })?;
                if open == 0 || all[open - 1].kind != Kind::Word {
                    return (all[open].kind == Kind::Open('(')).then_some(open);
                }
                k = open - 1;
            }
            Kind::Word | Kind::Literal => {}
            _ => return None,
        }
        if k >= 2 && of(content, &all[k - 1]) == "." {
            k -= 2;
            continue;
        }
        // `new Foo().equals(…)`: the chain starts further left.
        if k >= 1 && all[k - 1].kind == Kind::Word {
            return None;
        }
        return Some(k);
    }
}

/// In Java, `a.equals(b)` becomes `b.equals(a)` or `Objects.equals(a, b)`.
fn equals(
    text: &str,
    content: &str,
    all: &[Token],
    at: usize,
    column: usize,
    found: &mut Vec<QuickFix>,
) {
    for k in 2..all.len().saturating_sub(1) {
        if of(content, &all[k]) != "equals"
            || of(content, &all[k - 1]) != "."
            || all[k + 1].kind != Kind::Open('(')
        {
            continue;
        }
        let Some(start) = chain_start(content, all, k - 2) else {
            continue;
        };
        let Some(close) = closing_token(all, k + 1) else {
            continue;
        };
        let range = all[start].range.start..all[close].range.end;
        if column < range.start || column > range.end {
            continue;
        }
        let receiver = &content[all[start].range.start..all[k - 2].range.end];
        let argument = content[all[k + 1].range.end..all[close].range.start].trim();
        let inside = tokens(argument, "java");
        if argument.is_empty() || inside.iter().any(|t| of(argument, t) == ",") {
            continue;
        }
        if argument != "null" {
            let simple = lowest_precedence(argument, "java").is_none()
                && !inside
                    .iter()
                    .any(|t| matches!(t.kind, Kind::Stop | Kind::Other) && of(argument, t) != ".")
                && inside.first().is_none_or(|t| of(argument, t) != "new");
            let flipped = if simple {
                argument.to_string()
            } else {
                format!("({argument})")
            };
            found.push(fix(
                tr!("intention_flip_equals").to_string(),
                at + range.start..at + range.end,
                format!("{flipped}.equals({receiver})"),
            ));
        }
        let mut edits = vec![TextEdit {
            range: at + range.start..at + range.end,
            new_text: format!("Objects.equals({receiver}, {argument})"),
        }];
        if let Some(import) = objects_import(text) {
            edits.push(import);
        }
        found.push(QuickFix {
            title: tr!("intention_objects_equals").to_string(),
            edits,
        });
        return;
    }
}

/// The import of `java.util.Objects`, when the file does not have it.
fn objects_import(text: &str) -> Option<TextEdit> {
    let has = text.lines().any(|l| {
        matches!(
            l.trim(),
            "import java.util.Objects;" | "import java.util.*;"
        )
    });
    if has {
        return None;
    }
    let mut last_import = None;
    let mut package = None;
    let mut at = 0;
    while at <= text.len() {
        let line = line_range(text, at);
        let trimmed = text[line.clone()].trim();
        if trimmed.starts_with("import ") {
            last_import = Some(line.end);
        } else if trimmed.starts_with("package ") {
            package = Some(line.end);
        }
        if line.end >= text.len() {
            break;
        }
        at = line.end + 1;
    }
    let (range, new_text) = match (last_import, package) {
        (Some(end), _) => (end..end, "\nimport java.util.Objects;"),
        (None, Some(end)) => (end..end, "\n\nimport java.util.Objects;"),
        (None, None) => (0..0, "import java.util.Objects;\n\n"),
    };
    Some(TextEdit {
        range,
        new_text: new_text.to_string(),
    })
}

/// `(a)` and `x = (a + b);` lose their parentheses.
fn redundant_parens(
    content: &str,
    all: &[Token],
    at: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let loose = matches!(language, "rs" | "go" | "py");
    for (open, token) in all.iter().enumerate() {
        if token.kind != Kind::Open('(') {
            continue;
        }
        let Some(close) = closing_token(all, open) else {
            continue;
        };
        let on = |t: &Token| t.range.start <= column && column <= t.range.end;
        if !on(token) && !on(&all[close]) || close == open + 1 {
            continue;
        }
        let inner = &all[open + 1..close];
        let before = open.checked_sub(1).map(|k| (&all[k], of(content, &all[k])));
        let after = all.get(close + 1).map(|t| (t, of(content, t)));
        // A call, a cast, a tuple, the parameters of an arrow: they need them.
        if before
            .is_some_and(|(t, _)| matches!(t.kind, Kind::Word | Kind::Literal | Kind::Close(_)))
            || after.is_some_and(|(t, s)| {
                matches!(t.kind, Kind::Word | Kind::Literal | Kind::Open('('))
                    || matches!(s, "=>" | "->")
            })
        {
            continue;
        }
        let mut depth = 0;
        let mut top = Vec::new();
        for t in inner {
            match t.kind {
                Kind::Open(_) => depth += 1,
                Kind::Close(_) => depth -= 1,
                _ if depth == 0 => top.push(t),
                _ => {}
            }
        }
        if top
            .iter()
            .any(|t| matches!(of(content, t), "," | "for" | "yield" | "lambda"))
        {
            continue;
        }
        // A chain of names and calls, nothing that binds less than `.`.
        let chain = matches!(inner[0].kind, Kind::Word | Kind::Literal)
            && top.windows(2).all(|w| {
                !(matches!(w[0].kind, Kind::Word | Kind::Literal)
                    && matches!(w[1].kind, Kind::Word | Kind::Literal))
            })
            && top.iter().all(|t| match t.kind {
                Kind::Word | Kind::Literal => true,
                Kind::Other => matches!(of(content, t), "." | "::" | "?."),
                _ => false,
            })
            && !(inner[0].kind == Kind::Literal
                && after.is_some_and(|(_, s)| s == ".")
                && content[inner[0].range.clone()].starts_with(|c: char| c.is_ascii_digit()));
        // All the value of an assignment, a `return` or an argument.
        let opens = before.is_some_and(|(t, s)| {
            matches!(s, "=" | "return" | "," | "(" | "[")
                || loose && matches!(s, "if" | "while" | "elif" | "match")
                || t.kind == Kind::Open('(')
        });
        let ends = after.is_none_or(|(t, s)| {
            matches!(s, ";" | "," | ")" | "]")
                || loose && (s == ":" && language == "py" || t.kind == Kind::Open('{'))
        });
        let condition = before.is_some_and(|(_, s)| matches!(s, "if" | "while" | "elif" | "match"));
        if !(chain && !condition || opens && ends) {
            continue;
        }
        if condition && !loose {
            continue;
        }
        found.push(QuickFix {
            title: tr!("intention_remove_parens").to_string(),
            edits: vec![
                TextEdit {
                    range: at + all[close].range.start..at + all[close].range.end,
                    new_text: String::new(),
                },
                TextEdit {
                    range: at + token.range.start..at + token.range.end,
                    new_text: String::new(),
                },
            ],
        });
        return;
    }
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/expressions_tests.rs"]
mod tests;
