//! The intentions on literals: a concatenation into a template literal (JavaScript), `format!`
//! (Rust) or an f-string (Python), and a template literal back into a concatenation,
//! `.format(…)` into an f-string, the arguments of `format!` into the string, raw strings, two
//! strings joined, a Java text block, a character into a string and back, the base of a number,
//! its `_` separators and the case of its suffix.

use super::syntax::lowest_precedence;
use super::syntax::{
    Kind, Token, matching_close, precedence, scan_left, scan_right, split_top, tokens,
};
use super::{INDENT, fix, is_js, is_word, requote, word_at};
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
    let content = &text[line.clone()];
    if is_js(language) || language == "rs" || language == "py" {
        concatenation(content, line.start, column, language, found);
    }
    if language == "rs" {
        inline_arguments(content, line.start, column, found);
    }
    if language == "py" {
        format_call(content, line.start, column, found);
    }
    if language == "rs" || language == "py" {
        raw_string(content, line.start, column, language, found);
    }
    number_base(content, line.start, column, language, found);
    suffix_case(content, line.start, column, language, found);
    separators(content, line.start, column, language, found);
    join_strings(content, line.start, column, language, found);
    if is_js(language) {
        template_to_concatenation(content, line.start, column, found);
    }
    if language == "java" {
        text_block(content, line.start, column, found);
    }
    if matches!(language, "java" | "rs" | "kt" | "cs") {
        char_and_string(content, line.start, column, language, found);
    }
}

/// The token under the caret, or just before it.
fn token_at(tokens: &[Token], column: usize) -> Option<usize> {
    tokens
        .iter()
        .position(|t| t.range.start <= column && column < t.range.end)
        .or_else(|| tokens.iter().rposition(|t| t.range.end == column))
}

/// Whether a token's text is a plain string: `"…"` or `'…'`, with its quote.
fn plain_string(part: &str) -> Option<char> {
    let quote = part.chars().next()?;
    (matches!(quote, '"' | '\'') && part.len() >= 2 && part.ends_with(quote)).then_some(quote)
}

/// Whether `text` is one token of the language.
fn single(text: &str, language: &str) -> bool {
    tokens(text, language).len() == 1
}

/// The parts of the concatenation (`+`) around the caret, when one of them is a string.
fn concatenated(
    content: &str,
    column: usize,
    language: &str,
) -> Option<(Range<usize>, Vec<String>)> {
    let all = tokens(content, language);
    let k = token_at(&all, column)?;
    let p = precedence("+")?;
    // The token itself, then each pair of brackets around it, from the inside out.
    let mut groups = Vec::new();
    if matches!(all[k].kind, Kind::Literal | Kind::Word | Kind::Op("+")) {
        groups.push((k, k));
    }
    let mut depth = 0;
    for j in (0..=k).rev() {
        match all[j].kind {
            Kind::Close(_) if j < k => depth += 1,
            Kind::Open(_) if depth > 0 => depth -= 1,
            Kind::Open(_) => {
                if let Some(close) = closing_token(&all, j) {
                    groups.push((j, close));
                }
            }
            _ => {}
        }
    }
    for (open, close) in groups {
        let first = scan_left(&all, open, |q| q < p).unwrap_or(open);
        let last = scan_right(&all, close, |q| q < p).unwrap_or(close);
        let parts: Vec<String> = split_top(&all, first, last, "+")
            .into_iter()
            .map(|r| content[r].trim().to_string())
            .collect();
        let strings = parts
            .iter()
            .any(|p| single(p, language) && (plain_string(p).is_some() || p.starts_with('`')));
        if parts.len() >= 2 && strings {
            return Some((all[first].range.start..all[last].range.end, parts));
        }
    }
    None
}

/// The token that closes the bracket token `open`.
fn closing_token(tokens: &[Token], open: usize) -> Option<usize> {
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

/// `"a" + b` becomes `` `a${b}` ``, `format!("a{b}")` or `f"a{b}"`.
fn concatenation(
    content: &str,
    offset: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let Some((range, parts)) = concatenated(content, column, language) else {
        return;
    };
    let new_text = match language {
        "rs" => to_format(&parts),
        "py" => to_f_string(&parts),
        _ => Some(to_template(&parts)),
    };
    let Some(new_text) = new_text else {
        return;
    };
    let title = match language {
        "rs" => tr!("intention_format_macro"),
        "py" => tr!("intention_f_string"),
        _ => tr!("intention_template_literal"),
    };
    found.push(fix(
        title.to_string(),
        offset + range.start..offset + range.end,
        new_text,
    ));
}

/// The template literal of a JavaScript concatenation.
pub(super) fn to_template(parts: &[String]) -> String {
    // Numbers added before the first string are added, not joined.
    let first_string = parts
        .iter()
        .position(|p| plain_string(p).is_some() || p.starts_with('`'))
        .unwrap_or(0);
    let mut merged: Vec<String> = Vec::new();
    if first_string > 1 {
        merged.push(parts[..first_string].join(" + "));
    } else {
        merged.extend(parts[..first_string].iter().cloned());
    }
    merged.extend(parts[first_string..].iter().cloned());
    let mut out = String::from("`");
    for part in &merged {
        if let Some(quote) = plain_string(part).filter(|_| single(part, "js")) {
            let inner = &part[1..part.len() - 1];
            let mut chars = inner.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\\' if chars.peek() == Some(&quote) => {
                        out.push(quote);
                        chars.next();
                    }
                    '\\' => {
                        out.push('\\');
                        if let Some(next) = chars.next() {
                            out.push(next);
                        }
                    }
                    '`' => out.push_str("\\`"),
                    '$' if chars.peek() == Some(&'{') => out.push_str("\\$"),
                    _ => out.push(c),
                }
            }
        } else if part.starts_with('`') && single(part, "js") {
            out.push_str(&part[1..part.len() - 1]);
        } else {
            out.push_str("${");
            out.push_str(part);
            out.push('}');
        }
    }
    out.push('`');
    out
}

/// A Rust string literal, from a part: `"a"`, `"a".to_string()`, `String::from("a")`.
fn rust_literal(part: &str) -> Option<&str> {
    let part = part
        .strip_suffix(".to_string()")
        .or_else(|| part.strip_suffix(".to_owned()"))
        .or_else(|| {
            part.strip_prefix("String::from(")
                .and_then(|p| p.strip_suffix(')'))
        })
        .unwrap_or(part);
    (part.starts_with('"') && part.len() >= 2 && part.ends_with('"') && single(part, "rs"))
        .then(|| &part[1..part.len() - 1])
}

/// The `format!` of a Rust concatenation.
pub(super) fn to_format(parts: &[String]) -> Option<String> {
    let mut template = String::new();
    let mut arguments: Vec<String> = Vec::new();
    let mut strings = 0;
    for part in parts {
        if let Some(inner) = rust_literal(part) {
            strings += 1;
            template.push_str(&inner.replace('{', "{{").replace('}', "}}"));
            continue;
        }
        let value = part.strip_prefix('&').unwrap_or(part);
        let value = value
            .strip_suffix(".as_str()")
            .or_else(|| value.strip_suffix(".to_string()"))
            .or_else(|| value.strip_suffix(".to_owned()"))
            .unwrap_or(value)
            .trim();
        if value.chars().all(is_word) && value.chars().next().is_some_and(|c| !c.is_ascii_digit()) {
            template.push('{');
            template.push_str(value);
            template.push('}');
        } else {
            template.push_str("{}");
            arguments.push(value.to_string());
        }
    }
    if strings == 0 {
        return None;
    }
    let mut out = format!("format!(\"{template}\"");
    for argument in arguments {
        out.push_str(", ");
        out.push_str(&argument);
    }
    out.push(')');
    Some(out)
}

/// The f-string of a Python concatenation.
pub(super) fn to_f_string(parts: &[String]) -> Option<String> {
    let quote = parts.iter().find_map(|p| {
        let p = p.strip_prefix(['f', 'F']).unwrap_or(p);
        plain_string(p).filter(|_| single(p, "py"))
    })?;
    let mut out = format!("f{quote}");
    for part in parts {
        let formatted = part.strip_prefix(['f', 'F']);
        let bare = formatted.unwrap_or(part);
        if let Some(q) = plain_string(bare).filter(|_| single(bare, "py")) {
            let inner = &bare[1..bare.len() - 1];
            if q != quote && inner.contains(quote) {
                return None;
            }
            if formatted.is_some() {
                out.push_str(inner);
            } else {
                out.push_str(&inner.replace('{', "{{").replace('}', "}}"));
            }
            continue;
        }
        // A prefixed string (`r"…"`, `b"…"`) does not go into an f-string as it is.
        if single(part, "py") && part.ends_with(['"', '\'']) {
            return None;
        }
        let value = part
            .strip_prefix("str(")
            .and_then(|v| v.strip_suffix(')'))
            .filter(|v| !v.contains(['(', ')']) || single(v, "py"))
            .unwrap_or(part);
        if value.contains(quote) || value.contains('\\') {
            return None;
        }
        out.push('{');
        out.push_str(value);
        out.push('}');
    }
    out.push(quote);
    Some(out)
}

/// The arguments of a call, split at their top-level commas.
fn arguments(inside: &str, language: &str) -> Vec<String> {
    let all = tokens(inside, language);
    let mut parts = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    for token in &all {
        match token.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            Kind::Stop if depth == 0 && &inside[token.range.clone()] == "," => {
                parts.push(inside[start..token.range.start].trim().to_string());
                start = token.range.end;
            }
            _ => {}
        }
    }
    let rest = inside[start..].trim();
    if !rest.is_empty() {
        parts.push(rest.to_string());
    }
    parts
}

/// The placeholders of a format string: (range in the string, name, what follows the name).
fn placeholders(template: &str) -> Option<Vec<(Range<usize>, String, String)>> {
    let mut found = Vec::new();
    let mut i = 0;
    let bytes = template.as_bytes();
    while i < bytes.len() {
        match bytes[i] {
            b'{' if bytes.get(i + 1) == Some(&b'{') => i += 2,
            b'}' if bytes.get(i + 1) == Some(&b'}') => i += 2,
            b'{' => {
                let close = i + template[i..].find('}')?;
                let inside = &template[i + 1..close];
                let split = inside.find([':', '!']).unwrap_or(inside.len());
                found.push((
                    i..close + 1,
                    inside[..split].trim().to_string(),
                    inside[split..].to_string(),
                ));
                i = close + 1;
            }
            _ => i += 1,
        }
    }
    Some(found)
}

/// In Rust, `format!("{} is {:?}", name, value)` becomes `format!("{name} is {value:?}")`.
fn inline_arguments(content: &str, offset: usize, column: usize, found: &mut Vec<QuickFix>) {
    const MACROS: [&str; 10] = [
        "format!(",
        "print!(",
        "println!(",
        "eprint!(",
        "eprintln!(",
        "write!(",
        "writeln!(",
        "panic!(",
        "format_args!(",
        "unreachable!(",
    ];
    for name in MACROS {
        for (at, _) in content.match_indices(name) {
            if content[..at].chars().next_back().is_some_and(is_word) {
                continue;
            }
            let open = at + name.len() - 1;
            let Some(close) = matching_close(content, open, "rs") else {
                continue;
            };
            if column < at || column > close + 1 {
                continue;
            }
            let mut parts = arguments(&content[open + 1..close], "rs");
            // The writer of `write!` comes first.
            let writer = name.starts_with("write").then(|| parts.remove(0));
            if parts.is_empty() {
                continue;
            }
            let template = parts.remove(0);
            let Some(inner) = template
                .strip_prefix('"')
                .and_then(|t| t.strip_suffix('"'))
                .filter(|_| single(&template, "rs"))
            else {
                continue;
            };
            let Some(holes) = placeholders(inner) else {
                continue;
            };
            // Only positional `{}`: numbered or named ones are left alone.
            if holes.iter().any(|(_, name, _)| !name.is_empty()) || holes.len() != parts.len() {
                continue;
            }
            let mut out = String::new();
            let mut last = 0;
            let mut kept = Vec::new();
            let mut inlined = 0;
            for ((range, _, rest), argument) in holes.iter().zip(&parts) {
                out.push_str(&inner[last..range.start]);
                let simple = argument.chars().all(is_word)
                    && argument.chars().next().is_some_and(|c| !c.is_ascii_digit());
                if simple {
                    out.push_str(&format!("{{{argument}{rest}}}"));
                    inlined += 1;
                } else {
                    out.push_str(&inner[range.clone()]);
                    kept.push(argument.clone());
                }
                last = range.end;
            }
            out.push_str(&inner[last..]);
            if inlined == 0 {
                continue;
            }
            let mut all: Vec<String> = writer.into_iter().collect();
            all.push(format!("\"{out}\""));
            all.extend(kept);
            found.push(fix(
                tr!("intention_inline_format_args").to_string(),
                offset + open + 1..offset + close,
                all.join(", "),
            ));
            return;
        }
    }
}

/// In Python, `"{} is {x}".format(a, x=b)` becomes `f"{a} is {b}"`.
fn format_call(content: &str, offset: usize, column: usize, found: &mut Vec<QuickFix>) {
    let all = tokens(content, "py");
    for (k, token) in all.iter().enumerate() {
        let literal = &content[token.range.clone()];
        let Some(quote) = plain_string(literal) else {
            continue;
        };
        let is_format = all
            .get(k + 1)
            .is_some_and(|t| &content[t.range.clone()] == ".")
            && all
                .get(k + 2)
                .is_some_and(|t| &content[t.range.clone()] == "format")
            && all.get(k + 3).map(|t| t.kind) == Some(Kind::Open('('));
        if !is_format {
            continue;
        }
        let open = all[k + 3].range.start;
        let Some(close) = matching_close(content, open, "py") else {
            continue;
        };
        if column < token.range.start || column > close + 1 {
            continue;
        }
        let mut positional = Vec::new();
        let mut named = Vec::new();
        for argument in arguments(&content[open + 1..close], "py") {
            match argument.split_once('=') {
                Some((name, value))
                    if name.trim().chars().all(is_word) && !value.starts_with('=') =>
                {
                    named.push((name.trim().to_string(), value.trim().to_string()));
                }
                _ => positional.push(argument),
            }
        }
        let inner = &literal[1..literal.len() - 1];
        let Some(holes) = placeholders(inner) else {
            return;
        };
        let mut out = format!("f{quote}");
        let mut last = 0;
        let mut next = 0;
        for (range, name, rest) in &holes {
            out.push_str(&inner[last..range.start]);
            let value = if name.is_empty() {
                next += 1;
                positional.get(next - 1)
            } else if let Ok(index) = name.parse::<usize>() {
                positional.get(index)
            } else {
                named.iter().find(|(n, _)| n == name).map(|(_, v)| v)
            };
            let Some(value) = value else {
                return;
            };
            if value.contains(quote) || value.contains('\\') {
                return;
            }
            out.push_str(&format!("{{{value}{rest}}}"));
            last = range.end;
        }
        out.push_str(&inner[last..]);
        out.push(quote);
        found.push(fix(
            tr!("intention_f_string").to_string(),
            offset + token.range.start..offset + close + 1,
            out,
        ));
        return;
    }
}

/// `"C:\\dir"` becomes `r"C:\dir"`, and back.
fn raw_string(
    content: &str,
    offset: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let all = tokens(content, language);
    let Some(k) = token_at(&all, column) else {
        return;
    };
    let literal = &content[all[k].range.clone()];
    let range = offset + all[k].range.start..offset + all[k].range.end;
    if let Some(quote) = plain_string(literal) {
        if language == "rs" && quote == '\'' {
            return;
        }
        let inner = &literal[1..literal.len() - 1];
        // Only `\\` as escapes: a raw string says the same.
        let mut raw = String::new();
        let mut chars = inner.chars();
        let mut escapes = 0;
        while let Some(c) = chars.next() {
            if c == '\\' {
                if chars.next() != Some('\\') {
                    return;
                }
                escapes += 1;
            }
            raw.push(c);
        }
        if escapes == 0 || raw.ends_with('\\') && language == "py" {
            return;
        }
        found.push(fix(
            tr!("intention_raw_string").to_string(),
            range,
            format!("r{quote}{raw}{quote}"),
        ));
    } else if let Some(rest) = literal.strip_prefix(['r', 'R'])
        && let Some(quote) = plain_string(rest)
    {
        let inner = &rest[1..rest.len() - 1];
        if inner.contains(quote) {
            return;
        }
        found.push(fix(
            tr!("intention_plain_string").to_string(),
            range,
            format!("{quote}{}{quote}", inner.replace('\\', "\\\\")),
        ));
    }
}

/// The languages whose numbers the intentions know.
fn numeric(language: &str) -> bool {
    matches!(
        language,
        "js" | "ts"
            | "jsx"
            | "tsx"
            | "rs"
            | "py"
            | "java"
            | "c"
            | "cpp"
            | "cs"
            | "go"
            | "kt"
            | "php"
    )
}

const RUST_SUFFIXES: [&str; 12] = [
    "u8", "u16", "u32", "u64", "u128", "usize", "i8", "i16", "i32", "i64", "i128", "isize",
];

/// An integer literal: its value, its base and its suffix (`u8`, `L`, `n`…).
pub(super) fn parse_integer<'a>(word: &'a str, language: &str) -> Option<(u128, u32, &'a str)> {
    let (base, body) = match word.get(..2) {
        Some("0x" | "0X") => (16, &word[2..]),
        Some("0b" | "0B") => (2, &word[2..]),
        Some("0o" | "0O") => (8, &word[2..]),
        _ => (10, word),
    };
    let suffix_at = if language == "rs" {
        RUST_SUFFIXES
            .iter()
            .filter(|s| body.ends_with(**s))
            .map(|s| body.len() - s.len())
            .next()
            .map(|at| {
                if body[..at].ends_with('_') {
                    at - 1
                } else {
                    at
                }
            })
            .unwrap_or(body.len())
    } else {
        body.trim_end_matches(['l', 'L', 'u', 'U', 'n']).len()
    };
    let (digits, suffix) = body.split_at(suffix_at);
    let digits: String = digits.chars().filter(|c| *c != '_').collect();
    if digits.is_empty() {
        return None;
    }
    // `010` is octal in Java and C.
    if base == 10 && digits.len() > 1 && digits.starts_with('0') {
        return None;
    }
    let value = u128::from_str_radix(&digits, base).ok()?;
    Some((value, base, suffix))
}

/// `255` becomes `0xFF`, `0b1010` becomes `10`…
fn number_base(
    content: &str,
    offset: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if !numeric(language) {
        return;
    }
    let Some((range, word)) = word_at(content, column) else {
        return;
    };
    if !word.starts_with(|c: char| c.is_ascii_digit()) {
        return;
    }
    // A part of a decimal number: `1.5`.
    let before = content[..range.start].chars().next_back();
    let after = content[range.end..].chars().next();
    if before == Some('.')
        || after == Some('.') && content[range.end + 1..].starts_with(|c: char| c.is_ascii_digit())
    {
        return;
    }
    let Some((value, base, suffix)) = parse_integer(&word, language) else {
        return;
    };
    let octal = matches!(language, "py" | "js" | "ts" | "jsx" | "tsx" | "rs");
    for (target, title) in [
        (16, tr!("intention_to_hex")),
        (10, tr!("intention_to_decimal")),
        (2, tr!("intention_to_binary")),
        (8, tr!("intention_to_octal")),
    ] {
        if target == base || (target == 8 && !octal) {
            continue;
        }
        let digits = match target {
            16 => format!("0x{value:X}"),
            2 => format!("0b{value:b}"),
            8 => format!("0o{value:o}"),
            _ => value.to_string(),
        };
        found.push(fix(
            title.to_string(),
            offset + range.start..offset + range.end,
            format!("{digits}{suffix}"),
        ));
    }
}

/// `10l` becomes `10L`, `1.5F` becomes `1.5f`, in Java and the languages of C.
fn suffix_case(
    content: &str,
    offset: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if !matches!(language, "java" | "c" | "cpp" | "cs" | "kt") {
        return;
    }
    let part = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.';
    let column = column.min(content.len());
    let start = content[..column]
        .char_indices()
        .rev()
        .take_while(|(_, c)| part(*c))
        .last()
        .map_or(column, |(i, _)| i);
    let end = column
        + content[column..]
            .char_indices()
            .find(|(_, c)| !part(*c))
            .map_or(content.len() - column, |(i, _)| i);
    let literal = &content[start..end];
    if !literal.starts_with(|c: char| c.is_ascii_digit() || c == '.') || literal.len() < 2 {
        return;
    }
    let last = literal.chars().last().expect("a literal");
    let body = &literal[..literal.len() - 1];
    let hex = body.starts_with("0x") || body.starts_with("0X");
    let valid = if hex {
        matches!(last, 'l' | 'L')
    } else {
        matches!(last, 'l' | 'L' | 'f' | 'F' | 'd' | 'D')
            && body
                .chars()
                .all(|c| c.is_ascii_digit() || matches!(c, '.' | '_' | 'e' | 'E'))
            && body.chars().any(|c| c.is_ascii_digit())
    };
    if !valid {
        return;
    }
    let (other, title) = if last.is_ascii_lowercase() {
        (last.to_ascii_uppercase(), tr!("intention_uppercase_suffix"))
    } else {
        (last.to_ascii_lowercase(), tr!("intention_lowercase_suffix"))
    };
    let at = offset + end - 1;
    found.push(fix(title.to_string(), at..at + 1, other.to_string()));
}

/// The languages whose numbers may have `_` between their digits.
fn underscores(language: &str) -> bool {
    is_js(language) || matches!(language, "rs" | "py" | "java" | "kt" | "cs" | "go")
}

/// `1000000` becomes `1_000_000`, and `1_000_000` becomes `1000000`.
fn separators(
    content: &str,
    offset: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if !underscores(language) {
        return;
    }
    let Some((range, word)) = word_at(content, column) else {
        return;
    };
    if !word.starts_with(|c: char| c.is_ascii_digit()) {
        return;
    }
    let before = content[..range.start].chars().next_back();
    let after = content[range.end..].chars().next();
    if before == Some('.') || after == Some('.') {
        return;
    }
    let Some((_, base, suffix)) = parse_integer(&word, language) else {
        return;
    };
    let range = offset + range.start..offset + range.end;
    if word.contains('_') {
        found.push(fix(
            tr!("intention_remove_separators").to_string(),
            range,
            word.replace('_', ""),
        ));
        return;
    }
    let prefix = if base == 10 { "" } else { &word[..2] };
    let digits = &word[prefix.len()..word.len() - suffix.len()];
    let group = if base == 10 { 3 } else { 4 };
    if digits.len() <= 4 || base == 8 {
        return;
    }
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % group == 0 {
            grouped.push('_');
        }
        grouped.push(c);
    }
    found.push(fix(
        tr!("intention_add_separators").to_string(),
        range,
        format!("{prefix}{grouped}{suffix}"),
    ));
}

/// `"a" + "b"` becomes `"ab"`.
fn join_strings(
    content: &str,
    offset: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let double_only = matches!(language, "java" | "cs" | "kt" | "go");
    if !is_js(language) && language != "py" && !double_only {
        return;
    }
    let all = tokens(content, language);
    for k in 1..all.len().saturating_sub(1) {
        if all[k].kind != Kind::Op("+") {
            continue;
        }
        let (left, right) = (&all[k - 1], &all[k + 1]);
        if column < left.range.start || column > right.range.end {
            continue;
        }
        let first = &content[left.range.clone()];
        let second = &content[right.range.clone()];
        let (Some(quote), Some(other)) = (plain_string(first), plain_string(second)) else {
            continue;
        };
        if left.kind != Kind::Literal || right.kind != Kind::Literal {
            continue;
        }
        if double_only && (quote != '"' || other != '"') {
            continue;
        }
        // What binds more than `+` on either side takes one of the strings.
        let binds = |t: Option<&Token>| {
            t.is_some_and(|t| match t.kind {
                Kind::Op(op) => op != "+",
                Kind::Other => true,
                Kind::Open('(' | '[') => true,
                _ => false,
            })
        };
        if binds(k.checked_sub(2).map(|j| &all[j])) || binds(all.get(k + 2)) {
            continue;
        }
        let second = if other == quote {
            second.to_string()
        } else {
            requote(second, quote)
        };
        let inner = &first[1..first.len() - 1];
        // `"a$" + "b"` of Kotlin would read `$b`.
        if language == "kt" && inner.ends_with('$') {
            continue;
        }
        found.push(fix(
            tr!("intention_join_strings").to_string(),
            offset + left.range.start..offset + right.range.end,
            format!("{quote}{inner}{}", &second[1..]),
        ));
        return;
    }
}

/// `` `a${b}c` `` becomes `'a' + b + 'c'`.
fn template_to_concatenation(
    content: &str,
    offset: usize,
    column: usize,
    found: &mut Vec<QuickFix>,
) {
    let all = tokens(content, "js");
    let Some(k) = token_at(&all, column) else {
        return;
    };
    let literal = &content[all[k].range.clone()];
    if all[k].kind != Kind::Literal
        || !literal.starts_with('`')
        || literal.len() < 2
        || !literal.ends_with('`')
    {
        return;
    }
    let inner = &literal[1..literal.len() - 1];
    // (text, whether it is a value)
    let mut parts: Vec<(String, bool)> = Vec::new();
    let mut piece = String::new();
    let mut chars = inner.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            '\\' => {
                let Some((_, next)) = chars.next() else {
                    return;
                };
                match next {
                    '`' | '$' => piece.push(next),
                    _ => {
                        piece.push('\\');
                        piece.push(next);
                    }
                }
            }
            '\'' => piece.push_str("\\'"),
            '$' if chars.peek().is_some_and(|(_, n)| *n == '{') => {
                chars.next();
                let start = i + 2;
                let mut depth = 1;
                let mut end = None;
                for (j, d) in chars.by_ref() {
                    match d {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                end = Some(j);
                                break;
                            }
                        }
                        '`' | '\'' | '"' => return,
                        _ => {}
                    }
                }
                let Some(end) = end else {
                    return;
                };
                if !piece.is_empty() {
                    parts.push((std::mem::take(&mut piece), false));
                }
                let value = inner[start..end].trim();
                if value.is_empty() {
                    return;
                }
                parts.push((value.to_string(), true));
            }
            _ => piece.push(c),
        }
    }
    if !piece.is_empty() || parts.is_empty() {
        parts.push((piece, false));
    }
    let p = precedence("+").expect("an operator");
    let mut out: Vec<String> = parts
        .iter()
        .map(|(part, value)| {
            if !value {
                format!("'{part}'")
            } else if lowest_precedence(part, "js").is_some_and(|q| q <= p)
                || tokens(part, "js").iter().any(|t| t.kind == Kind::Stop)
            {
                format!("({part})")
            } else {
                part.clone()
            }
        })
        .collect();
    // Two values first would be added, not joined.
    let string_soon =
        parts.first().is_some_and(|(_, v)| !v) || parts.get(1).is_some_and(|(_, v)| !v);
    if !string_soon {
        out.insert(0, "''".to_string());
    }
    found.push(fix(
        tr!("intention_template_to_concat").to_string(),
        offset + all[k].range.start..offset + all[k].range.end,
        out.join(" + "),
    ));
}

/// In Java, a string with `\n` becomes a text block.
fn text_block(content: &str, offset: usize, column: usize, found: &mut Vec<QuickFix>) {
    let all = tokens(content, "java");
    let Some(k) = token_at(&all, column) else {
        return;
    };
    let literal = &content[all[k].range.clone()];
    if all[k].kind != Kind::Literal
        || plain_string(literal) != Some('"')
        || literal.starts_with("\"\"\"")
    {
        return;
    }
    let inner = &literal[1..literal.len() - 1];
    let mut value = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => value.push('\n'),
                Some('"') => value.push('"'),
                Some(next) => {
                    value.push('\\');
                    value.push(next);
                }
                None => return,
            }
        } else {
            value.push(c);
        }
    }
    if !value.contains('\n') || value.contains("\"\"\"") || value.ends_with('"') {
        return;
    }
    let ends_line = value.ends_with('\n');
    let body = value.strip_suffix('\n').unwrap_or(&value);
    // A text block drops the blanks at the end of its lines.
    if body.split('\n').any(|l| l.ends_with([' ', '\t'])) {
        return;
    }
    let indent = &content[..content.len() - content.trim_start().len()];
    let pad = format!("{indent}{INDENT}");
    let mut out = String::from("\"\"\"");
    for l in body.split('\n') {
        out.push('\n');
        if !l.is_empty() {
            out.push_str(&pad);
            out.push_str(l);
        }
    }
    if ends_line {
        out.push('\n');
        out.push_str(&pad);
    }
    out.push_str("\"\"\"");
    found.push(fix(
        tr!("intention_text_block").to_string(),
        offset + all[k].range.start..offset + all[k].range.end,
        out,
    ));
}

/// `'a'` becomes `"a"`, and a string of one character becomes a character.
fn char_and_string(
    content: &str,
    offset: usize,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let all = tokens(content, language);
    let Some(k) = token_at(&all, column) else {
        return;
    };
    let literal = &content[all[k].range.clone()];
    if all[k].kind != Kind::Literal {
        return;
    }
    let range = offset + all[k].range.start..offset + all[k].range.end;
    let Some(quote) = plain_string(literal) else {
        return;
    };
    let inner = &literal[1..literal.len() - 1];
    let one = inner.chars().count() == 1 && inner != "\\"
        || inner.len() == 2
            && inner.starts_with('\\')
            && matches!(&inner[1..], "n" | "t" | "r" | "0" | "\\" | "'" | "\"");
    if !one {
        return;
    }
    let (title, new_text) = if quote == '\'' {
        let character = match inner {
            "\\'" => "'",
            "\"" => "\\\"",
            _ => inner,
        };
        (
            tr!("intention_to_string_literal"),
            format!("\"{character}\""),
        )
    } else {
        let character = match inner {
            "\\\"" => "\"",
            "'" => "\\'",
            _ => inner,
        };
        (tr!("intention_to_char_literal"), format!("'{character}'"))
    };
    found.push(fix(title.to_string(), range, new_text));
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/literals_tests.rs"]
mod tests;
