//! A light reading of the brace languages the IDE has no parser for (Kotlin, C#): their words
//! outside comments and strings, the brackets left open, and completion with their keywords and
//! the names of the file. Each language reads its declarations from the words ([`Decl`]). It is
//! what the editor knows until the language server answers, or without it.

use crate::languages::{
    Completion, CompletionItem, Diagnostic, ItemKind, Location, Severity, Symbol,
};
use std::ops::Range;

/// How the comments and strings of a language are written.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Its words that are not names.
    pub keywords: &'static [&'static str],
    /// `/* /* */ */` is one comment (Kotlin).
    pub nested_comments: bool,
    /// The strings of C#: `@"…"` where `""` is a quote, `$"…{x}…"`, and `#` directives.
    pub csharp: bool,
    /// The source of its problems (`kotlin`).
    pub source: &'static str,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// A name or a keyword.
    Word,
    Number,
    /// A string or a character.
    Literal,
    Punct(char),
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Token {
    pub kind: Kind,
    pub range: Range<usize>,
}

/// The words of a text, and what is no code.
#[derive(Default, Debug)]
pub struct Lexed {
    pub tokens: Vec<Token>,
    /// Comments and strings left open.
    pub errors: Vec<Diagnostic>,
    /// The comments and strings: no completion there. A line comment goes to the end of its line.
    pub quiet: Vec<(Range<usize>, bool)>,
}

impl Lexed {
    /// Whether `offset` is in a comment or a string.
    pub fn is_quiet(&self, offset: usize) -> bool {
        self.quiet
            .iter()
            .any(|(r, line)| r.start < offset && (offset < r.end || (*line && offset == r.end)))
    }
}

fn error(range: Range<usize>, message: String, spec: &Spec) -> Diagnostic {
    Diagnostic {
        range,
        severity: Severity::Error,
        message,
        source: spec.source.into(),
    }
}

fn is_word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The end of a string that starts at `at` with its prefix (`@$"`), or None when it is not closed.
fn string_end(text: &str, at: usize, spec: &Spec) -> Result<usize, usize> {
    let bytes = text.as_bytes();
    let mut i = at;
    let (mut verbatim, mut dollars) = (false, 0);
    while i < bytes.len() && spec.csharp && matches!(bytes[i], b'@' | b'$') {
        if bytes[i] == b'@' {
            verbatim = true;
        } else {
            dollars += 1;
        }
        i += 1;
    }
    let interpolated = !spec.csharp || dollars > 0;
    let quotes = bytes[i..].iter().take_while(|b| **b == b'"').count();
    if quotes >= 3 {
        // A raw string: closed by as many quotes as opened it.
        let mut j = i + quotes;
        while j < bytes.len() {
            if bytes[j] == b'"' {
                let run = bytes[j..].iter().take_while(|b| **b == b'"').count();
                if run >= quotes {
                    return Ok(j + run);
                }
                j += run;
                continue;
            }
            if !spec.csharp && interpolated && bytes[j] == b'$' && bytes.get(j + 1) == Some(&b'{') {
                j = hole_end(text, j + 2, spec)?;
                continue;
            }
            j += 1;
        }
        return Err(text.len());
    }
    if quotes == 2 && !verbatim {
        return Ok(i + 2);
    }
    let mut j = i + 1;
    while j < bytes.len() {
        match bytes[j] {
            b'"' if verbatim && bytes.get(j + 1) == Some(&b'"') => j += 2,
            b'"' => return Ok(j + 1),
            b'\\' if !verbatim => j += 2,
            b'\n' if !verbatim => return Err(j),
            b'$' if !spec.csharp && bytes.get(j + 1) == Some(&b'{') => {
                j = hole_end(text, j + 2, spec)?;
            }
            b'{' if spec.csharp && interpolated => {
                if bytes.get(j + 1) == Some(&b'{') {
                    j += 2;
                } else {
                    j = hole_end(text, j + 1, spec)?;
                }
            }
            _ => j += 1,
        }
    }
    Err(text.len())
}

/// The end of the code in a string (`${…}`, `{…}`), its strings skipped.
fn hole_end(text: &str, from: usize, spec: &Spec) -> Result<usize, usize> {
    let bytes = text.as_bytes();
    let mut depth = 1;
    let mut j = from;
    while j < bytes.len() {
        match bytes[j] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Ok(j + 1);
                }
            }
            b'"' => {
                j = string_end(text, j, spec)?;
                continue;
            }
            b'\n' if spec.csharp => return Err(j),
            _ => {}
        }
        j += 1;
    }
    Err(text.len())
}

/// The end of a character literal at `at` (`'a'`, `'\n'`, `'\u0041'`), when it is one.
fn char_end(bytes: &[u8], at: usize) -> Option<usize> {
    let mut j = at + 1;
    if bytes.get(j) == Some(&b'\\') {
        j += 2;
    } else {
        j += 1;
    }
    while j < bytes.len() && j < at + 12 {
        match bytes[j] {
            b'\'' => return Some(j + 1),
            b'\n' => return None,
            _ => j += 1,
        }
    }
    None
}

/// The tokens of `text`.
pub fn lex(text: &str, spec: &Spec) -> Lexed {
    let bytes = text.as_bytes();
    let mut out = Lexed::default();
    let mut i = 0;
    let mut line_start = true;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            line_start = true;
            i += 1;
            continue;
        }
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        let at_line_start = std::mem::replace(&mut line_start, false);
        // Comments.
        if b == b'/' && bytes.get(i + 1) == Some(&b'/') {
            let end = text[i..].find('\n').map_or(text.len(), |n| i + n);
            out.quiet.push((i..end, true));
            i = end;
            continue;
        }
        if b == b'/' && bytes.get(i + 1) == Some(&b'*') {
            let mut depth = 1;
            let mut j = i + 2;
            while j < bytes.len() && depth > 0 {
                if bytes[j] == b'*' && bytes.get(j + 1) == Some(&b'/') {
                    depth -= 1;
                    j += 2;
                } else if spec.nested_comments
                    && bytes[j] == b'/'
                    && bytes.get(j + 1) == Some(&b'*')
                {
                    depth += 1;
                    j += 2;
                } else {
                    j += 1;
                }
            }
            if depth > 0 {
                out.errors.push(error(
                    i..i + 2,
                    tr!("lexical.unclosed_comment").into(),
                    spec,
                ));
            }
            out.quiet.push((i..j.min(text.len()), false));
            i = j.min(text.len());
            continue;
        }
        if spec.csharp && b == b'#' && at_line_start {
            let end = text[i..].find('\n').map_or(text.len(), |n| i + n);
            out.quiet.push((i..end, true));
            i = end;
            continue;
        }
        // Strings.
        let prefixed = spec.csharp
            && matches!(b, b'@' | b'$')
            && bytes[i..]
                .iter()
                .skip_while(|c| matches!(c, b'@' | b'$'))
                .next()
                == Some(&b'"');
        if b == b'"' || prefixed {
            match string_end(text, i, spec) {
                Ok(end) => {
                    out.quiet.push((i..end, false));
                    out.tokens.push(Token {
                        kind: Kind::Literal,
                        range: i..end,
                    });
                    i = end;
                }
                Err(end) => {
                    out.errors
                        .push(error(i..i + 1, tr!("lexical.unclosed_string").into(), spec));
                    out.quiet.push((i..end, true));
                    i = end;
                }
            }
            continue;
        }
        if b == b'\''
            && let Some(end) = char_end(bytes, i)
        {
            out.tokens.push(Token {
                kind: Kind::Literal,
                range: i..end,
            });
            out.quiet.push((i..end, false));
            i = end;
            continue;
        }
        let c = text[i..].chars().next().unwrap_or(' ');
        // Words: `name`, `` `a name` `` in Kotlin, `@class` in C#.
        if b == b'`' && !spec.csharp {
            if let Some(n) = text[i + 1..].find(['`', '\n'])
                && bytes[i + 1 + n] == b'`'
            {
                out.tokens.push(Token {
                    kind: Kind::Word,
                    range: i..i + n + 2,
                });
                i += n + 2;
                continue;
            }
        }
        let verbatim_name =
            spec.csharp && b == b'@' && text[i + 1..].chars().next().is_some_and(is_word_start);
        if is_word_start(c) || verbatim_name {
            let start = i;
            i += c.len_utf8();
            while let Some(next) = text[i..].chars().next().filter(|c| is_word(*c)) {
                i += next.len_utf8();
            }
            out.tokens.push(Token {
                kind: Kind::Word,
                range: start..i,
            });
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len()
                && (bytes[i].is_ascii_alphanumeric()
                    || bytes[i] == b'_'
                    || (bytes[i] == b'.' && bytes.get(i + 1).is_some_and(u8::is_ascii_digit)))
            {
                i += 1;
            }
            out.tokens.push(Token {
                kind: Kind::Number,
                range: start..i,
            });
            continue;
        }
        out.tokens.push(Token {
            kind: Kind::Punct(c),
            range: i..i + c.len_utf8(),
        });
        i += c.len_utf8();
    }
    out
}

/// The text of a token; a Kotlin name between backticks without them.
pub fn word<'a>(text: &'a str, token: &Token) -> &'a str {
    let raw = &text[token.range.clone()];
    raw.strip_prefix('`')
        .and_then(|r| r.strip_suffix('`'))
        .or_else(|| raw.strip_prefix('@'))
        .unwrap_or(raw)
}

/// The comments and strings left open, and the brackets that do not match.
pub fn syntax_errors(text: &str, spec: &Spec) -> Vec<Diagnostic> {
    let lexed = lex(text, spec);
    let mut errors = lexed.errors;
    let mut open: Vec<(char, Range<usize>)> = Vec::new();
    for token in &lexed.tokens {
        let Kind::Punct(c) = token.kind else {
            continue;
        };
        match c {
            '(' | '[' | '{' => open.push((c, token.range.clone())),
            ')' | ']' | '}' => {
                let opener = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                if open.last().is_some_and(|(o, _)| *o == opener) {
                    open.pop();
                } else if let Some(at) = open.iter().rposition(|(o, _)| *o == opener) {
                    // The brackets opened after it are the ones not closed.
                    for (o, range) in open.drain(at + 1..) {
                        errors.push(error(range, trf!("lexical.unclosed", bracket = o), spec));
                    }
                    open.pop();
                } else {
                    errors.push(error(
                        token.range.clone(),
                        trf!("lexical.unexpected", bracket = c),
                        spec,
                    ));
                }
            }
            _ => {}
        }
        if errors.len() > 50 {
            break;
        }
    }
    for (o, range) in open {
        errors.push(error(range, trf!("lexical.unclosed", bracket = o), spec));
    }
    errors.sort_by_key(|d| d.range.start);
    errors
}

/// The name at `offset` (the caret may be just after it).
pub fn name_at(lexed: &Lexed, offset: usize) -> Option<&Token> {
    lexed
        .tokens
        .iter()
        .find(|t| t.kind == Kind::Word && t.range.start <= offset && offset <= t.range.end)
}

/// Every place of the name at `offset` in the file, the keywords excepted.
pub fn highlights(text: &str, offset: usize, spec: &Spec) -> Vec<Range<usize>> {
    let lexed = lex(text, spec);
    let Some(name) = name_at(&lexed, offset).map(|t| word(text, t)) else {
        return Vec::new();
    };
    if spec.keywords.contains(&name) {
        return Vec::new();
    }
    lexed
        .tokens
        .iter()
        .filter(|t| t.kind == Kind::Word && word(text, t) == name)
        .map(|t| t.range.clone())
        .collect()
}

/// A declaration of a file.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Decl {
    pub name: String,
    pub kind: ItemKind,
    /// The bytes of its name.
    pub range: Range<usize>,
    /// Its parameters, shown after the name.
    pub detail: String,
    /// The namespaces or the package it is in, and the types around it.
    pub namespace: String,
    pub parents: Vec<String>,
    /// How deep it is in the structure of the file.
    pub depth: usize,
    /// The annotations (Kotlin) or attributes (C#) before it, by their short names.
    pub annotations: Vec<String>,
    /// Its modifiers (`static`, `override`).
    pub modifiers: Vec<String>,
}

pub fn symbols(decls: &[Decl]) -> Vec<Symbol> {
    decls
        .iter()
        .map(|d| Symbol {
            name: d.name.clone(),
            kind: d.kind,
            detail: d.detail.clone(),
            range: d.range.clone(),
            depth: d.depth,
        })
        .collect()
}

/// Where the name at `offset` is declared in the file.
pub fn definition(text: &str, offset: usize, spec: &Spec, decls: &[Decl]) -> Vec<Location> {
    let lexed = lex(text, spec);
    let Some(token) = name_at(&lexed, offset) else {
        return Vec::new();
    };
    let name = word(text, token);
    decls
        .iter()
        .filter(|d| d.name == name && d.range != token.range)
        .map(|d| Location::in_text(None, text, d.range.clone()))
        .collect()
}

/// The parameters of a declaration: the text between the parentheses at `open`, on one line.
pub fn parameters(text: &str, tokens: &[Token], open: usize) -> String {
    let mut depth = 0;
    for (i, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            Kind::Punct('(') => depth += 1,
            Kind::Punct(')') => {
                depth -= 1;
                if depth == 0 {
                    let raw = &text[tokens[open].range.start..token.range.end];
                    let one: String = raw.split_whitespace().collect::<Vec<_>>().join(" ");
                    return one.chars().take(100).collect();
                }
            }
            _ => {}
        }
        if i > open + 400 {
            break;
        }
    }
    String::new()
}

/// The index after the brackets that open at `at` (`<…>`, `(…)`), or `at` when none opens there.
pub fn skip_group(tokens: &[Token], at: usize, open: char, close: char) -> usize {
    if tokens.get(at).map(|t| t.kind) != Some(Kind::Punct(open)) {
        return at;
    }
    let mut depth = 0;
    for (i, token) in tokens.iter().enumerate().skip(at) {
        if token.kind == Kind::Punct(open) {
            depth += 1;
        } else if token.kind == Kind::Punct(close) {
            depth -= 1;
            if depth == 0 {
                return i + 1;
            }
        } else if matches!(token.kind, Kind::Punct(';' | '{' | '}')) {
            return i;
        }
    }
    tokens.len()
}

/// Completion without the server: the keywords and the names of the file. None after a `.`,
/// where only the server knows the members, and in comments and strings.
pub fn complete(
    text: &str,
    offset: usize,
    explicit: bool,
    spec: &Spec,
    decls: &[Decl],
) -> Option<Completion> {
    let offset = offset.min(text.len());
    let mut from = offset;
    for (i, c) in text[..offset].char_indices().rev() {
        if !is_word(c) {
            break;
        }
        from = i;
    }
    if text[..from].ends_with('.') || (from == offset && !explicit) {
        return None;
    }
    let lexed = lex(text, spec);
    if lexed.is_quiet(offset) {
        return None;
    }
    let mut seen = std::collections::HashSet::new();
    let mut items = Vec::new();
    for decl in decls {
        if seen.insert(decl.name.clone()) {
            items.push(
                CompletionItem::new(decl.name.clone(), decl.kind)
                    .detail(decl.detail.clone())
                    .rank(30),
            );
        }
    }
    for keyword in spec.keywords {
        if seen.insert(keyword.to_string()) {
            items.push(CompletionItem::new(*keyword, ItemKind::Keyword).rank(60));
        }
    }
    for token in &lexed.tokens {
        // The word being typed is no candidate.
        if token.kind != Kind::Word || token.range.start == from {
            continue;
        }
        let name = word(text, token);
        if items.len() < 2000 && seen.insert(name.to_string()) {
            items.push(CompletionItem::new(name, ItemKind::Text).rank(50));
        }
    }
    Some(Completion { from, items })
}

#[cfg(test)]
#[path = "../../../test/languages/lexical/tests.rs"]
mod tests;
