//! The small reading of code the intentions need: the tokens of a line, the operands of an
//! operator, matching brackets, the blocks of an `if`, the negation of a condition.

use super::{INDENT, is_word, line_range};
use std::ops::Range;

/// What a token of a line is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A name or a keyword that is part of an expression.
    Word,
    /// A string, a character or a number.
    Literal,
    /// A binary operator, with its precedence in [`precedence`].
    Op(&'static str),
    Open(char),
    Close(char),
    /// What ends an expression: `,`, `;`, `=`, `=>`, `?`, `:`, `return`, `if`…
    Stop,
    /// The rest: `.`, `!`, `::`, a unary sign…
    Other,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    pub range: Range<usize>,
    pub kind: Kind,
}

/// The symbols, longest first.
const SYMBOLS: [&str; 49] = [
    "===", "!==", "**=", "<<=", ">>=", "...", "**", "==", "!=", "<=", ">=", "&&", "||", "<<", ">>",
    "=>", "->", "+=", "-=", "*=", "/=", "%=", "&=", "|=", "^=", "::", "?.", "??", "++", "--", "<",
    ">", "+", "-", "*", "/", "%", "&", "|", "^", "=", "?", ":", ",", ";", "!", ".", "~", "@",
];

/// Words that end an expression on their left or start one on their right.
const STOP_WORDS: [&str; 16] = [
    "return", "if", "while", "let", "const", "var", "yield", "case", "throw", "else", "elif",
    "for", "match", "assert", "del", "from",
];

/// The precedence of a binary operator, the lowest binding the least.
pub fn precedence(op: &str) -> Option<u8> {
    Some(match op {
        "||" | "??" | "or" => 1,
        "&&" | "and" => 2,
        "|" => 3,
        "^" => 4,
        "&" => 5,
        "==" | "!=" | "===" | "!==" | "is" | "in" => 6,
        "<" | ">" | "<=" | ">=" => 7,
        "<<" | ">>" => 8,
        "+" | "-" => 9,
        "*" | "/" | "%" => 10,
        "**" => 11,
        _ => return None,
    })
}

/// Whether `'` at the start of `rest` opens a Rust character, not a lifetime.
fn rust_char(rest: &str) -> bool {
    let mut chars = rest.chars().skip(1);
    match chars.next() {
        Some('\\') => true,
        Some(_) => chars.next() == Some('\''),
        None => false,
    }
}

/// The end (after the closing quote) of the string that opens at `start` with `quote`.
fn string_end(line: &str, start: usize, quote: char) -> usize {
    let mut escaped = false;
    for (i, c) in line[start + quote.len_utf8()..].char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == quote {
            return start + quote.len_utf8() + i + c.len_utf8();
        }
    }
    line.len()
}

/// The tokens of a line of code (or of an expression), comments left out.
pub fn tokens(line: &str, language: &str) -> Vec<Token> {
    let python = language == "py";
    let rust = language == "rs";
    let mut out: Vec<Token> = Vec::new();
    let mut i = 0;
    while i < line.len() {
        let rest = &line[i..];
        let c = rest.chars().next().expect("inside the line");
        if c.is_whitespace() {
            i += c.len_utf8();
            continue;
        }
        if (!python && rest.starts_with("//")) || (python && c == '#') {
            break;
        }
        if !python && rest.starts_with("/*") {
            i = rest.find("*/").map_or(line.len(), |e| i + e + 2);
            continue;
        }
        if c == '"' || c == '`' || (c == '\'' && (!rust || rust_char(rest))) {
            let end = string_end(line, i, c);
            out.push(Token {
                range: i..end,
                kind: Kind::Literal,
            });
            i = end;
            continue;
        }
        if c == '\'' {
            // A Rust lifetime.
            i += 1;
            continue;
        }
        if is_word(c) || c == '$' {
            let mut end = i;
            while let Some(next) = line[end..].chars().next() {
                if is_word(next) || next == '$' {
                    end += next.len_utf8();
                } else {
                    break;
                }
            }
            let word = &line[i..end];
            // A prefixed string: r"…", f"…", b'…'.
            if (python || rust)
                && word.len() <= 2
                && word.chars().all(|w| "rRbBfFuU".contains(w))
                && let Some(quote @ ('"' | '\'')) = line[end..].chars().next()
            {
                let close = string_end(line, end, quote);
                out.push(Token {
                    range: i..close,
                    kind: Kind::Literal,
                });
                i = close;
                continue;
            }
            let kind = if c.is_ascii_digit() {
                Kind::Literal
            } else if python && matches!(word, "and" | "or" | "is" | "in") {
                Kind::Op(match word {
                    "and" => "and",
                    "or" => "or",
                    "is" => "is",
                    _ => "in",
                })
            } else if STOP_WORDS.contains(&word) || (python && word == "lambda") {
                Kind::Stop
            } else {
                Kind::Word
            };
            out.push(Token {
                range: i..end,
                kind,
            });
            i = end;
            continue;
        }
        let kind = match c {
            '(' | '[' | '{' => Some(Kind::Open(c)),
            ')' | ']' | '}' => Some(Kind::Close(c)),
            _ => None,
        };
        if let Some(kind) = kind {
            out.push(Token {
                range: i..i + 1,
                kind,
            });
            i += 1;
            continue;
        }
        if let Some(symbol) = SYMBOLS.iter().find(|s| rest.starts_with(**s)) {
            let kind = if precedence(symbol).is_some() {
                Kind::Op(symbol)
            } else if symbol.ends_with('=') && !matches!(*symbol, "!=" | "<=" | ">=")
                || matches!(*symbol, "=>" | "->" | "?" | ":" | "," | ";")
            {
                Kind::Stop
            } else {
                Kind::Other
            };
            out.push(Token {
                range: i..i + symbol.len(),
                kind,
            });
            i += symbol.len();
            continue;
        }
        out.push(Token {
            range: i..i + c.len_utf8(),
            kind: Kind::Other,
        });
        i += c.len_utf8();
    }
    // A sign or a reference is not a binary operator.
    for k in 0..out.len() {
        if let Kind::Op("-" | "+" | "&" | "*") = out[k].kind {
            let unary = k == 0
                || matches!(
                    out[k - 1].kind,
                    Kind::Op(_) | Kind::Open(_) | Kind::Stop | Kind::Other
                );
            if unary {
                out[k].kind = Kind::Other;
            }
        }
    }
    out
}

/// The first token of the expression that ends just before token `at`: going left while the
/// operators bind more than `stop` says.
pub fn scan_left(tokens: &[Token], at: usize, stop: impl Fn(u8) -> bool) -> Option<usize> {
    let mut depth = 0;
    let mut start = None;
    let mut k = at;
    while k > 0 {
        k -= 1;
        match tokens[k].kind {
            Kind::Close(c) => {
                if c == '}' && depth == 0 {
                    break;
                }
                depth += 1;
            }
            Kind::Open(_) => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            Kind::Stop if depth == 0 => break,
            Kind::Op(op) if depth == 0 && precedence(op).is_some_and(&stop) => break,
            _ => {}
        }
        start = Some(k);
    }
    start
}

/// The last token of the expression that starts just after token `at`.
pub fn scan_right(tokens: &[Token], at: usize, stop: impl Fn(u8) -> bool) -> Option<usize> {
    let mut depth = 0;
    let mut end = None;
    for (k, token) in tokens.iter().enumerate().skip(at + 1) {
        match token.kind {
            Kind::Open(c) => {
                if c == '{' && depth == 0 {
                    break;
                }
                depth += 1;
            }
            Kind::Close(_) => {
                if depth == 0 {
                    break;
                }
                depth -= 1;
            }
            Kind::Stop if depth == 0 => break,
            Kind::Op(op) if depth == 0 && precedence(op).is_some_and(&stop) => break,
            _ => {}
        }
        end = Some(k);
    }
    end
}

/// The operands of the binary operator token `at`, as ranges of the line.
pub fn operands(tokens: &[Token], at: usize) -> Option<(Range<usize>, Range<usize>)> {
    let Kind::Op(op) = tokens.get(at)?.kind else {
        return None;
    };
    let p = precedence(op)?;
    let start = scan_left(tokens, at, |q| q < p)?;
    let end = scan_right(tokens, at, |q| q <= p)?;
    Some((
        tokens[start].range.start..tokens[at - 1].range.end,
        tokens[at + 1].range.start..tokens[end].range.end,
    ))
}

/// The parts of the tokens `first..=last` between the operators `op` at their top level.
pub fn split_top(tokens: &[Token], first: usize, last: usize, op: &str) -> Vec<Range<usize>> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = tokens[first].range.start;
    for k in first..=last {
        match tokens[k].kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            Kind::Op(o) if depth == 0 && o == op && k > first => {
                parts.push(start..tokens[k - 1].range.end);
                start = tokens
                    .get(k + 1)
                    .map_or(tokens[k].range.end, |t| t.range.start);
            }
            _ => {}
        }
    }
    parts.push(start..tokens[last].range.end);
    parts
}

/// The operators at the top level of an expression (outside its brackets).
pub fn top_operators(tokens: &[Token]) -> Vec<usize> {
    let mut depth = 0i32;
    let mut found = Vec::new();
    for (k, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            Kind::Op(_) if depth == 0 => found.push(k),
            _ => {}
        }
    }
    found
}

/// The lowest precedence at the top level of `expr`, if it has an operator there.
pub fn lowest_precedence(expr: &str, language: &str) -> Option<u8> {
    let tokens = tokens(expr, language);
    top_operators(&tokens)
        .into_iter()
        .filter_map(|k| match tokens[k].kind {
            Kind::Op(op) => precedence(op),
            _ => None,
        })
        .min()
}

/// `expr` in parentheses when it binds less than an operator of precedence `p`.
pub fn paren_if(expr: &str, p: u8, language: &str) -> String {
    if lowest_precedence(expr, language).is_some_and(|q| q < p) {
        format!("({expr})")
    } else {
        expr.to_string()
    }
}

/// Whether `expr` is in one pair of parentheses from start to end.
pub fn in_parens(expr: &str, language: &str) -> bool {
    let tokens = tokens(expr, language);
    if tokens.len() < 2
        || tokens[0].kind != Kind::Open('(')
        || tokens[tokens.len() - 1].kind != Kind::Close(')')
    {
        return false;
    }
    let mut depth = 0;
    for (k, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => {
                depth -= 1;
                if depth == 0 && k + 1 < tokens.len() {
                    return false;
                }
            }
            _ => {}
        }
    }
    true
}

/// The opposite of a condition: `!a` for `a`, `a` for `!a`, `a >= b` for `a < b`,
/// `!(a && b)` for `a && b`; `not` in Python.
pub fn negate(expr: &str, language: &str) -> String {
    let expr = expr.trim();
    let python = language == "py";
    let tokens = tokens(expr, language);
    let tops = top_operators(&tokens);
    let not = if python { "not " } else { "!" };
    let wrap = |e: &str| {
        if python {
            format!("not ({e})")
        } else {
            format!("!({e})")
        }
    };
    let unwrap = |rest: &str| {
        let rest = rest.trim();
        if in_parens(rest, language) {
            rest[1..rest.len() - 1].trim().to_string()
        } else {
            rest.to_string()
        }
    };
    // `not` binds less than a comparison, more than `and` and `or`.
    if python
        && let Some(rest) = expr.strip_prefix("not ")
        && lowest_precedence(rest, language).is_none_or(|p| p > 2)
    {
        return unwrap(rest);
    }
    if tops.is_empty() {
        // `!a.b()` is one operand: `!a || b` has an operator.
        if !python && let Some(rest) = expr.strip_prefix('!') {
            return unwrap(rest);
        }
        return format!("{not}{expr}");
    }
    let lowest = tops
        .iter()
        .filter_map(|&k| match tokens[k].kind {
            Kind::Op(op) => precedence(op).map(|p| (k, op, p)),
            _ => None,
        })
        .min_by_key(|(_, _, p)| *p);
    let Some((k, op, p)) = lowest else {
        return wrap(expr);
    };
    let alone = tops
        .iter()
        .filter(|&&j| matches!(tokens[j].kind, Kind::Op(o) if precedence(o) == Some(p)))
        .count()
        == 1;
    let opposite = match op {
        "==" => Some("!="),
        "!=" => Some("=="),
        "===" => Some("!=="),
        "!==" => Some("==="),
        "<" => Some(">="),
        ">" => Some("<="),
        "<=" => Some(">"),
        ">=" => Some("<"),
        _ => None,
    };
    match opposite {
        Some(opposite) if alone => {
            let range = tokens[k].range.clone();
            format!("{}{opposite}{}", &expr[..range.start], &expr[range.end..])
        }
        _ => wrap(expr),
    }
}

/// Languages whose conditions are in parentheses: `if (a) {`.
pub fn paren_condition(language: &str) -> Option<bool> {
    match language {
        "js" | "ts" | "jsx" | "tsx" | "java" | "c" | "cpp" | "cs" | "php" | "kt" => Some(true),
        "rs" | "go" => Some(false),
        _ => None,
    }
}

/// Calls `found` with each bracket of `text` from `start` on, strings and comments left out,
/// until it answers `true`.
fn brackets(
    text: &str,
    start: usize,
    language: &str,
    mut found: impl FnMut(char, usize) -> bool,
) -> bool {
    let rust = language == "rs";
    let python = language == "py";
    let mut i = start;
    while i < text.len() {
        let rest = &text[i..];
        let c = rest.chars().next().expect("inside the text");
        if (!python && rest.starts_with("//")) || (python && c == '#') {
            i = rest.find('\n').map_or(text.len(), |e| i + e);
            continue;
        }
        if !python && rest.starts_with("/*") {
            i = rest.find("*/").map_or(text.len(), |e| i + e + 2);
            continue;
        }
        if c == '"' || c == '`' || (c == '\'' && (!rust || rust_char(rest))) {
            let line_end = if c == '`' {
                text.len()
            } else {
                rest.find('\n').map_or(text.len(), |e| i + e)
            };
            i = string_end(&text[..line_end], i, c).max(i + 1);
            continue;
        }
        if matches!(c, '(' | ')' | '[' | ']' | '{' | '}') && found(c, i) {
            return true;
        }
        i += c.len_utf8();
    }
    false
}

/// Where the bracket that opens at `open` closes.
pub fn matching_close(text: &str, open: usize, language: &str) -> Option<usize> {
    let mut depth = 0;
    let mut close = None;
    brackets(text, open, language, |c, i| {
        if matches!(c, '(' | '[' | '{') {
            depth += 1;
        } else {
            depth -= 1;
            if depth == 0 {
                close = Some(i);
                return true;
            }
        }
        false
    });
    close
}

/// Where the bracket that closes at `close` opens.
pub fn matching_open(text: &str, close: usize, language: &str) -> Option<usize> {
    let mut stack = Vec::new();
    let mut open = None;
    brackets(text, 0, language, |c, i| {
        if matches!(c, '(' | '[' | '{') {
            stack.push(i);
        } else {
            let start = stack.pop();
            if i == close {
                open = start;
                return true;
            }
        }
        false
    });
    open
}

/// The `{` of the innermost block of braces open at `at`.
pub fn enclosing_brace(text: &str, at: usize, language: &str) -> Option<usize> {
    let mut stack: Vec<(char, usize)> = Vec::new();
    brackets(text, 0, language, |c, i| {
        if i >= at {
            return true;
        }
        if matches!(c, '(' | '[' | '{') {
            stack.push((c, i));
        } else {
            stack.pop();
        }
        false
    });
    stack
        .into_iter()
        .rev()
        .find(|(c, _)| *c == '{')
        .map(|(_, i)| i)
}

/// The leading blanks of a line.
pub fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start().len()]
}

/// The lines of `block` after its first one lose `by` at their start.
pub fn dedent_after_first(block: &str, by: &str) -> String {
    let mut out = String::new();
    for (n, piece) in block.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
            let indent = indent_of(piece);
            let cut = if piece.starts_with(by) {
                by.len()
            } else {
                indent.len().min(by.len())
            };
            out.push_str(&piece[cut..]);
        } else {
            out.push_str(piece);
        }
    }
    out
}

/// The lines of `block` after its first one get `by` at their start, empty ones left alone.
pub fn indent_after_first(block: &str, by: &str) -> String {
    let mut out = String::new();
    for (n, piece) in block.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
            if !piece.trim().is_empty() {
                out.push_str(by);
            }
        }
        out.push_str(piece);
    }
    out
}

/// The indentation one level deeper than `outer`, as the inner line shows it.
pub fn shift(outer: &str, inner: &str) -> String {
    inner
        .strip_prefix(outer)
        .filter(|s| !s.is_empty())
        .unwrap_or(INDENT)
        .to_string()
}

/// An `if` with a block, as `if (cond) {…} else {…}` in braces languages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct If {
    /// Where `if` is.
    pub start: usize,
    pub condition: Range<usize>,
    pub then_open: usize,
    pub then_close: usize,
    /// `else`, its `{` and its `}`.
    pub otherwise: Option<(usize, usize, usize)>,
    /// `else if` follows.
    pub else_if: Option<usize>,
}

/// The `if` that starts at `start` (on `if`) and ends its line with `{`.
pub fn if_from(text: &str, start: usize, language: &str) -> Option<If> {
    let parens = paren_condition(language)?;
    let rest = text[start..].strip_prefix("if")?;
    if !rest.starts_with([' ', '(']) {
        return None;
    }
    let head_end = line_range(text, start).end;
    let (condition, then_open) = if parens {
        let open = start + 2 + rest.find('(')?;
        if !text[start + 2..open].trim().is_empty() {
            return None;
        }
        let close = matching_close(text, open, language)?;
        let brace = close + 1 + text[close + 1..].find(|c: char| !c.is_whitespace())?;
        if !text[brace..].starts_with('{') || brace >= head_end {
            return None;
        }
        (open + 1..close, brace)
    } else {
        let brace = start + text[start..head_end].rfind('{')?;
        let condition = start + 3..brace;
        let cond = text[condition.clone()].trim();
        if cond.is_empty() || cond.starts_with("let ") {
            return None;
        }
        (condition, brace)
    };
    if !text[then_open + 1..head_end].trim().is_empty() {
        return None;
    }
    let raw = &text[condition.clone()];
    let condition = condition.start + (raw.len() - raw.trim_start().len())
        ..condition.end - (raw.len() - raw.trim_end().len());
    let then_close = matching_close(text, then_open, language)?;
    let after = then_close + 1;
    let next = after + text[after..].len() - text[after..].trim_start().len();
    let mut otherwise = None;
    let mut else_if = None;
    if let Some(tail) = text[next..].strip_prefix("else")
        && tail.starts_with([' ', '{', '\n'])
    {
        let more = next + 4 + tail.len() - tail.trim_start().len();
        if text[more..].starts_with('{') {
            let close = matching_close(text, more, language)?;
            otherwise = Some((next, more, close));
        } else if text[more..].starts_with("if") {
            else_if = Some(more);
        }
    }
    Some(If {
        start,
        condition,
        then_open,
        then_close,
        otherwise,
        else_if,
    })
}

/// The `if` of the line `line`: it starts there, or its `}` (and `else`) is there.
pub fn if_around(text: &str, line: &Range<usize>, language: &str) -> Option<If> {
    let content = &text[line.clone()];
    let first = line.start + content.len() - content.trim_start().len();
    if content.trim_start().starts_with("if") {
        return if_from(text, first, language);
    }
    if content.trim_start().starts_with('}') {
        let open = matching_open(text, first, language)?;
        let head = line_range(text, open);
        let head_content = &text[head.clone()];
        let start = head.start + head_content.len() - head_content.trim_start().len();
        let found = if_from(text, start, language)?;
        return (found.then_open == open).then_some(found);
    }
    None
}

/// The end (after its last `}`) of the chain `if … else if … else …` that starts at `start`.
pub fn chain_end(text: &str, start: usize, language: &str) -> Option<usize> {
    let mut at = start;
    loop {
        let found = if_from(text, at, language)?;
        if let Some((_, _, close)) = found.otherwise {
            return Some(close + 1);
        }
        match found.else_if {
            Some(next) => at = next,
            None => return Some(found.then_close + 1),
        }
    }
}

/// The lines of a Python block under the line `head`: from the start of its first line to the end
/// of its last one, blank lines at the end left out.
pub fn py_block(text: &str, head: &Range<usize>) -> Option<Range<usize>> {
    let outer = indent_of(&text[head.clone()]).len();
    let start = head.end + 1;
    if start >= text.len() {
        return None;
    }
    let mut end = None;
    let mut at = start;
    while at < text.len() {
        let line = line_range(text, at);
        let content = &text[line.clone()];
        if !content.trim().is_empty() {
            if indent_of(content).len() <= outer {
                break;
            }
            end = Some(line.end);
        }
        at = line.end + 1;
    }
    end.map(|end| start..end)
}

/// A Python `if cond:` with its block, and the `else:` block when there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PyIf {
    pub start: usize,
    pub condition: Range<usize>,
    pub body: Range<usize>,
    /// The `else:` line and its block.
    pub otherwise: Option<(Range<usize>, Range<usize>)>,
}

/// The Python `if` of the line `line`.
pub fn py_if(text: &str, line: &Range<usize>) -> Option<PyIf> {
    let content = &text[line.clone()];
    let trimmed = content.trim();
    let start = line.start + indent_of(content).len();
    let condition = trimmed.strip_prefix("if ")?.strip_suffix(':')?;
    if condition.trim().is_empty() {
        return None;
    }
    let condition_start = start + 3 + (condition.len() - condition.trim_start().len());
    let condition = condition_start..condition_start + condition.trim().len();
    let body = py_block(text, line)?;
    let mut otherwise = None;
    let next = line_range(text, (body.end + 1).min(text.len()));
    if body.end < text.len() {
        let next_content = &text[next.clone()];
        if next_content.trim() == "else:" && indent_of(next_content) == indent_of(content) {
            otherwise = py_block(text, &next).map(|block| (next.clone(), block));
        }
    }
    Some(PyIf {
        start,
        condition,
        body,
        otherwise,
    })
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/syntax_tests.rs"]
mod tests;
