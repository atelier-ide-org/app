//! The intentions on statements: split a declaration from its assignment or join them, put an
//! expression in a variable, arrow functions and functions, a `for` over indexes into a
//! `for…of`, `await` and `async`, compound assignments, Rust's `Some(…)`, `Ok(…)` and `?`, sort
//! the imports, join a line with the next one.

use super::syntax::{
    Kind, Token, indent_of, lowest_precedence, matching_close, matching_open, paren_if, precedence,
    scan_right, tokens, top_operators,
};
use super::{INDENT, fix, is_js, is_word, line_range};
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
    split_declaration(text, line, column, language, found);
    join_declaration(text, line, language, found);
    introduce_variable(text, line, language, found);
    compound_assignment(text, line, language, found);
    if is_js(language) {
        arrow_to_function(text, line, column, found);
        function_to_arrow(text, line, column, found);
        arrow_body(text, line, column, found);
        for_of(text, line, language, found);
        add_await(text, line, found);
        make_async(text, line, found);
    }
    if matches!(language, "java" | "cs" | "cpp") {
        for_of(text, line, language, found);
    }
    if language == "rs" {
        wrap_value(text, line, found);
        question_mark(text, line, column, found);
    }
    sort_imports(text, line, language, found);
    join_lines(text, line, language, found);
}

/// The text of a token.
pub(super) fn of<'a>(content: &'a str, token: &Token) -> &'a str {
    &content[token.range.clone()]
}

/// Whether `word` is a name a variable may have.
pub(super) fn identifier(word: &str) -> bool {
    word.chars()
        .next()
        .is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
        && word.chars().all(|c| is_word(c) || c == '$')
}

/// Whether something ends the expression at its top level: `,`, `=`, `return`…
fn stops_at_top(tokens: &[Token]) -> bool {
    let mut depth = 0i32;
    tokens.iter().any(|token| {
        match token.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        depth == 0 && token.kind == Kind::Stop
    })
}

/// The `=` that assigns at the top level of a line, as a token index.
pub(super) fn assignment(tokens: &[Token], content: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (k, token) in tokens.iter().enumerate() {
        match token.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            Kind::Stop if depth == 0 && of(content, token) == "=" => return Some(k),
            _ => {}
        }
    }
    None
}

/// A comma at the top level of the tokens from `from` on.
fn top_comma(tokens: &[Token], content: &str, from: usize) -> bool {
    let mut depth = 0i32;
    tokens.iter().skip(from).any(|token| {
        match token.kind {
            Kind::Open(_) => depth += 1,
            Kind::Close(_) => depth -= 1,
            _ => {}
        }
        depth == 0 && of(content, token) == ","
    })
}

/// The name a declaration's left side declares (`let x: T`, `const x`, `int x`, `let mut x`),
/// and the left side to keep when the value goes to an assignment.
pub(super) fn declared(left: &str, language: &str) -> Option<(String, String)> {
    let words: Vec<&str> = left.split_whitespace().collect();
    let name = match language {
        "rs" => {
            let rest = left.strip_prefix("let ")?.trim_start();
            let rest = rest.strip_prefix("mut ").unwrap_or(rest).trim_start();
            rest.split(':').next()?.trim()
        }
        "java" | "c" | "cpp" | "cs" => {
            const NOT_TYPES: [&str; 7] = ["return", "throw", "new", "else", "case", "yield", "var"];
            if words.len() < 2 || NOT_TYPES.contains(&words[0]) || left.contains(['(', '.', '=']) {
                return None;
            }
            words.last()?
        }
        _ if is_js(language) => {
            let rest = ["let ", "const ", "var "]
                .iter()
                .find_map(|k| left.strip_prefix(k))?;
            rest.split(':').next()?.trim()
        }
        _ => return None,
    };
    if !identifier(name) {
        return None;
    }
    // A `const` that is assigned later is a `let`.
    let left = match left.strip_prefix("const ") {
        Some(rest) if is_js(language) => format!("let {rest}"),
        _ => left.to_string(),
    };
    Some((name.to_string(), left))
}

/// `let x = 1;` becomes `let x;` and `x = 1;`.
fn split_declaration(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let tokens = tokens(content, language);
    let Some(eq) = assignment(&tokens, content) else {
        return;
    };
    if column > tokens[eq].range.start || top_comma(&tokens, content, eq) {
        return;
    }
    let left = content[indent.len()..tokens[eq].range.start].trim_end();
    let Some((name, left)) = declared(left, language) else {
        return;
    };
    let right = content[tokens[eq].range.end..].trim();
    let semicolon = if right.ends_with(';') { ";" } else { "" };
    let value = right.trim_end_matches(';').trim_end();
    if value.is_empty() || (semicolon.is_empty() && !is_js(language)) {
        return;
    }
    found.push(fix(
        tr!("intention_split_declaration").to_string(),
        line.clone(),
        format!("{indent}{left}{semicolon}\n{indent}{name} = {value}{semicolon}"),
    ));
}

/// The next line that is not blank.
pub(super) fn next_line(text: &str, line: &Range<usize>) -> Option<Range<usize>> {
    let mut at = line.end + 1;
    while at < text.len() {
        let next = line_range(text, at);
        if !text[next.clone()].trim().is_empty() {
            return Some(next);
        }
        at = next.end + 1;
    }
    None
}

/// `let x;` and `x = 1;` become `let x = 1;`.
fn join_declaration(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let Some(left) = trimmed.strip_suffix(';') else {
        return;
    };
    if left.contains('=') {
        return;
    }
    let Some((name, _)) = declared(left, language) else {
        return;
    };
    let Some(next) = next_line(text, line) else {
        return;
    };
    let assigned = text[next.clone()].trim();
    let Some(value) = assigned
        .strip_prefix(name.as_str())
        .and_then(|rest| rest.trim_start().strip_prefix('='))
        .filter(|rest| !rest.starts_with('='))
        .and_then(|rest| rest.trim().strip_suffix(';'))
    else {
        return;
    };
    found.push(fix(
        tr!("intention_join_declaration").to_string(),
        line.start..next.end,
        format!("{indent}{left} = {};", value.trim()),
    ));
}

/// The name of a variable for the value of a call: `getUser(id)` gives `user`.
pub(super) fn variable_name(expression: &str, language: &str) -> String {
    let tokens = tokens(expression, language);
    let open = tokens
        .last()
        .filter(|t| t.kind == Kind::Close(')'))
        .and_then(|_| {
            let mut depth = 0;
            tokens.iter().rposition(|t| {
                match t.kind {
                    Kind::Close(_) => depth += 1,
                    Kind::Open(_) => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
        });
    let callee = open
        .and_then(|open| open.checked_sub(1))
        .map(|k| &tokens[k])
        .filter(|t| t.kind == Kind::Word)
        .map(|t| &expression[t.range.clone()]);
    let Some(callee) = callee else {
        return "value".to_string();
    };
    let mut name = callee.to_string();
    for prefix in ["get_", "to_", "as_", "into_", "read_", "load_", "find_"] {
        if let Some(rest) = name.strip_prefix(prefix).filter(|r| !r.is_empty()) {
            name = rest.to_string();
        }
    }
    for prefix in [
        "get", "to", "as", "load", "fetch", "find", "create", "read", "compute", "build",
    ] {
        if let Some(rest) = name.strip_prefix(prefix)
            && rest.chars().next().is_some_and(char::is_uppercase)
        {
            name = rest.to_string();
            break;
        }
    }
    let mut chars = name.chars();
    let first = chars.next().map(|c| c.to_lowercase().collect::<String>());
    let name = first.unwrap_or_default() + chars.as_str();
    const RESERVED: [&str; 13] = [
        "new", "class", "function", "default", "if", "for", "let", "const", "var", "return",
        "match", "type", "self",
    ];
    if name.is_empty() || RESERVED.contains(&name.as_str()) {
        "value".to_string()
    } else {
        name
    }
}

/// A call alone on its line becomes the value of a new variable: `const user = getUser();`.
fn introduce_variable(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let keyword = match language {
        "rs" => "let ",
        "java" | "cs" => "var ",
        "kt" => "val ",
        "py" => "",
        _ if is_js(language) => "const ",
        _ => return,
    };
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let (expression, semicolon) = match trimmed.strip_suffix(';') {
        Some(e) => (e.trim_end(), ";"),
        None if matches!(language, "py" | "kt") || is_js(language) => (trimmed, ""),
        None => return,
    };
    let tokens = tokens(expression, language);
    if tokens.first().map(|t| t.kind) != Some(Kind::Word)
        || tokens.last().map(|t| t.kind) != Some(Kind::Close(')'))
        || stops_at_top(&tokens)
        || tokens.iter().any(|t| t.kind == Kind::Open('{'))
        || !top_operators(&tokens).is_empty()
    {
        return;
    }
    const STATEMENTS: [&str; 10] = [
        "delete", "super", "this", "print", "assert", "yield", "do", "typeof", "void", "console",
    ];
    if STATEMENTS.contains(&&expression[tokens[0].range.clone()]) {
        return;
    }
    // A macro call in Rust is most often a statement: `println!(…)`.
    if language == "rs" && expression.contains("!(") {
        return;
    }
    let name = variable_name(expression, language);
    found.push(fix(
        tr!("intention_introduce_variable").to_string(),
        line.clone(),
        format!("{indent}{keyword}{name} = {expression}{semicolon}"),
    ));
}

/// `x = x + 1;` becomes `x += 1;`, and `x += 1;` becomes `x = x + 1;`.
fn compound_assignment(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    if language.is_empty() {
        return;
    }
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let (statement, semicolon) = match trimmed.strip_suffix(';') {
        Some(s) => (s.trim_end(), ";"),
        None => (trimmed, ""),
    };
    let all = tokens(statement, language);
    let Some(eq) = all.iter().position(|t| t.kind == Kind::Stop) else {
        return;
    };
    let symbol = &statement[all[eq].range.clone()];
    let target = statement[..all[eq].range.start].trim();
    let target_tokens = tokens(target, language);
    // A name or a field: `x`, `self.count`, `a.b`.
    if target.is_empty()
        || target.contains(' ')
        || target_tokens.first().map(|t| t.kind) != Some(Kind::Word)
        || !target_tokens
            .iter()
            .all(|t| matches!(t.kind, Kind::Word | Kind::Other))
    {
        return;
    }
    let value = statement[all[eq].range.end..].trim();
    if value.is_empty() {
        return;
    }
    const OPERATORS: [&str; 10] = ["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>"];
    if symbol == "=" {
        // `x = x + y`: `y` must bind more than the operator.
        let Some(rest) = value.strip_prefix(target) else {
            return;
        };
        let rest_tokens = tokens(rest, language);
        // Alone, `+ 1` reads as a sign: the operator is known by its text.
        let Some(op) = rest_tokens
            .first()
            .and_then(|t| OPERATORS.iter().find(|o| **o == &rest[t.range.clone()]))
            .copied()
        else {
            return;
        };
        if !rest.starts_with(' ') {
            return;
        }
        let operand = rest[rest_tokens[0].range.end..].trim();
        let p = precedence(op).expect("an operator");
        if operand.is_empty() || lowest_precedence(operand, language).is_some_and(|q| q <= p) {
            return;
        }
        found.push(fix(
            tr!("intention_compound_assignment").to_string(),
            line.clone(),
            format!("{indent}{target} {op}= {operand}{semicolon}"),
        ));
    } else if let Some(op) = symbol.strip_suffix('=').filter(|op| OPERATORS.contains(op)) {
        let p = precedence(op).expect("an operator");
        let operand = paren_if(value, p + 1, language);
        found.push(fix(
            tr!("intention_expand_assignment").to_string(),
            line.clone(),
            format!("{indent}{target} = {target} {op} {operand}{semicolon}"),
        ));
    }
}

/// The first token of the parameters of the arrow whose `=>` is the token `arrow`.
fn arrow_parameters(tokens: &[Token], content: &str, arrow: usize) -> Option<usize> {
    let before = arrow.checked_sub(1)?;
    match tokens[before].kind {
        Kind::Close(')') => {
            let mut depth = 0;
            (0..=before).rev().find(|&k| {
                match tokens[k].kind {
                    Kind::Close(_) => depth += 1,
                    Kind::Open(_) => depth -= 1,
                    _ => {}
                }
                depth == 0
            })
        }
        // Not the return type of `(a): T =>`.
        Kind::Word
            if identifier(of(content, &tokens[before]))
                && (before == 0 || of(content, &tokens[before - 1]) != ":") =>
        {
            Some(before)
        }
        _ => None,
    }
}

/// The end (in the line) of the expression body of an arrow that starts at token `from`.
fn expression_end(tokens: &[Token], from: usize) -> Option<usize> {
    scan_right(tokens, from.checked_sub(1)?, |_| false).map(|k| tokens[k].range.end)
}

/// The `=>` of the line nearest the caret.
fn nearest_arrow(tokens: &[Token], content: &str, column: usize) -> Option<usize> {
    tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == Kind::Stop && of(content, t) == "=>")
        .min_by_key(|(_, t)| t.range.start.abs_diff(column))
        .map(|(k, _)| k)
}

/// `const f = (a) => a + 1;` becomes `function f(a) { return a + 1; }`, and an arrow given to a
/// call becomes a `function (a) { … }`.
fn arrow_to_function(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let tokens = tokens(content, "js");
    let Some(arrow) = nearest_arrow(&tokens, content, column) else {
        return;
    };
    let Some(first) = arrow_parameters(&tokens, content, arrow) else {
        return;
    };
    let parameters = if tokens[first].kind == Kind::Word {
        format!("({})", of(content, &tokens[first]))
    } else {
        content[tokens[first].range.start..tokens[arrow - 1].range.end].to_string()
    };
    let is_async = first > 0 && of(content, &tokens[first - 1]) == "async";
    let start_token = if is_async { first - 1 } else { first };
    let async_ = if is_async { "async " } else { "" };
    let Some(body_token) = tokens.get(arrow + 1) else {
        return;
    };
    // The declaration form: `[export] const f = … => …`, the arrow being all the value.
    let mut k = 0;
    let export = if tokens.first().is_some_and(|t| of(content, t) == "export") {
        k += 1;
        "export "
    } else {
        ""
    };
    let declared = (tokens
        .get(k)
        .is_some_and(|t| matches!(of(content, t), "const" | "let" | "var"))
        && tokens
            .get(k + 1)
            .is_some_and(|t| t.kind == Kind::Word && identifier(of(content, t)))
        && tokens.get(k + 2).is_some_and(|t| of(content, t) == "=")
        && k + 3 == start_token)
        .then(|| of(content, &tokens[k + 1]));
    if body_token.kind == Kind::Open('{') {
        let open = line.start + body_token.range.start;
        let Some(close) = matching_close(text, open, "js") else {
            return;
        };
        let body = &text[open..=close];
        if let Some(name) = declared {
            let end = if text[close + 1..].starts_with(';') {
                close + 2
            } else {
                close + 1
            };
            found.push(fix(
                tr!("intention_arrow_to_function").to_string(),
                line.start + indent.len()..end,
                format!("{export}{async_}function {name}{parameters} {body}"),
            ));
        } else {
            found.push(fix(
                tr!("intention_arrow_to_function").to_string(),
                line.start + tokens[start_token].range.start..close + 1,
                format!("{async_}function {parameters} {body}"),
            ));
        }
        return;
    }
    let Some(end) = expression_end(&tokens, arrow + 1) else {
        return;
    };
    let expression = content[body_token.range.start..end].trim();
    match declared {
        Some(name) => {
            let rest = content[end..].trim();
            if !rest.is_empty() && rest != ";" {
                return;
            }
            found.push(fix(
                tr!("intention_arrow_to_function").to_string(),
                line.clone(),
                format!(
                    "{indent}{export}{async_}function {name}{parameters} {{\n{indent}{INDENT}return {expression};\n{indent}}}"
                ),
            ));
        }
        None => found.push(fix(
            tr!("intention_arrow_to_function").to_string(),
            line.start + tokens[start_token].range.start..line.start + end,
            format!("{async_}function {parameters} {{ return {expression}; }}"),
        )),
    }
}

/// Whether a function body uses what an arrow function would not have.
fn uses_own_this(body: &str) -> bool {
    tokens(body, "js").iter().any(|t| {
        t.kind == Kind::Word && matches!(&body[t.range.clone()], "this" | "arguments" | "super")
    })
}

/// The value of a block that only returns it: `{ return x; }` gives `x`, an object in parentheses.
fn returned(inner: &str) -> Option<String> {
    let value = inner
        .trim()
        .strip_prefix("return ")?
        .strip_suffix(';')?
        .trim();
    if value.contains(';') || value.contains('\n') {
        return None;
    }
    Some(if value.starts_with('{') {
        format!("({value})")
    } else {
        value.to_string()
    })
}

/// `function f(a) { … }` becomes `const f = (a) => { … };`, `function (a) { return x; }` becomes
/// `(a) => x`.
fn function_to_arrow(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let tokens = tokens(content, "js");
    let Some(keyword) = tokens
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == Kind::Word && of(content, t) == "function")
        .min_by_key(|(_, t)| t.range.start.abs_diff(column))
        .map(|(k, _)| k)
    else {
        return;
    };
    // `function*` is a generator.
    if content[tokens[keyword].range.end..].starts_with('*') {
        return;
    }
    let name = tokens
        .get(keyword + 1)
        .filter(|t| t.kind == Kind::Word)
        .map(|t| of(content, t));
    let open_paren = keyword + 1 + usize::from(name.is_some());
    if tokens.get(open_paren).map(|t| t.kind) != Some(Kind::Open('(')) {
        return;
    }
    let Some(close_paren) = matching_close(content, tokens[open_paren].range.start, "js") else {
        return;
    };
    let after = &content[close_paren + 1..];
    let Some(brace) = after.find('{') else {
        return;
    };
    // The return type of TypeScript stays: `(a): number => …`.
    let return_type = after[..brace].trim();
    let parameters = &content[tokens[open_paren].range.start..=close_paren];
    let open = line.start + close_paren + 1 + brace;
    let Some(close) = matching_close(text, open, "js") else {
        return;
    };
    let body = &text[open..=close];
    if uses_own_this(body) {
        return;
    }
    let is_async = keyword > 0 && of(content, &tokens[keyword - 1]) == "async";
    let start = tokens[if is_async { keyword - 1 } else { keyword }]
        .range
        .start;
    let async_ = if is_async { "async " } else { "" };
    let signature = format!("{async_}{parameters}{return_type} =>");
    let single = returned(&text[open + 1..close]);
    let value = single.as_deref().unwrap_or(body);
    match name {
        // A declaration: only at the start of its line.
        Some(name) => {
            let export = match content[indent.len()..start].trim() {
                "" => "",
                "export" => "export ",
                _ => return,
            };
            found.push(fix(
                tr!("intention_function_to_arrow").to_string(),
                line.start + indent.len()..close + 1,
                format!("{export}const {name} = {signature} {value};"),
            ));
        }
        None => found.push(fix(
            tr!("intention_function_to_arrow").to_string(),
            line.start + start..close + 1,
            format!("{signature} {value}"),
        )),
    }
}

/// `(a) => a + 1` becomes `(a) => { return a + 1; }`, and back.
fn arrow_body(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let tokens = tokens(content, "js");
    let Some(arrow) = nearest_arrow(&tokens, content, column) else {
        return;
    };
    let Some(body) = tokens.get(arrow + 1) else {
        return;
    };
    if body.kind == Kind::Open('{') {
        let open = line.start + body.range.start;
        let Some(close) = matching_close(text, open, "js") else {
            return;
        };
        let Some(value) = returned(&text[open + 1..close]) else {
            return;
        };
        found.push(fix(
            tr!("intention_arrow_expression").to_string(),
            open..close + 1,
            value,
        ));
    } else {
        let Some(end) = expression_end(&tokens, arrow + 1) else {
            return;
        };
        let expression = content[body.range.start..end].trim();
        // `({ a })` is an object: its parentheses go with the braces.
        let expression = expression
            .strip_prefix('(')
            .and_then(|e| e.strip_suffix(')'))
            .filter(|e| e.trim_start().starts_with('{'))
            .unwrap_or(expression);
        found.push(fix(
            tr!("intention_arrow_braces").to_string(),
            line.start + body.range.start..line.start + end,
            format!("{{ return {expression}; }}"),
        ));
    }
}

/// The singular of a collection's name, for the element of a loop.
pub(super) fn element_name(collection: &str) -> String {
    let last = collection
        .rsplit(['.', ':'])
        .next()
        .unwrap_or(collection)
        .trim_end_matches("()");
    let name = if let Some(stem) = last.strip_suffix("ies") {
        format!("{stem}y")
    } else if last.ends_with("ss") {
        String::new()
    } else if let Some(stem) = last.strip_suffix('s') {
        stem.to_string()
    } else if let Some(stem) = last.strip_suffix("List") {
        stem.to_string()
    } else {
        String::new()
    };
    if identifier(&name) {
        name
    } else {
        "element".to_string()
    }
}

/// Whether `word` is in `text` as a word of its own.
pub(super) fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i].chars().next_back();
        let after = text[i + word.len()..].chars().next();
        !before.is_some_and(|c| is_word(c) || c == '$' || c == '.')
            && !after.is_some_and(|c| is_word(c) || c == '$')
    })
}

/// `for (let i = 0; i < a.length; i++) { … a[i] … }` becomes `for (const x of a) { … x … }`;
/// in Java, `for (var x : a)`, over `a.length` or `list.size()`; `foreach (var x in a)` in C#
/// and `for (auto& x : a)` in C++.
fn for_of(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let trimmed = content.trim();
    let Some(inside) = trimmed
        .strip_prefix("for (")
        .and_then(|r| r.strip_suffix('{'))
        .map(str::trim_end)
        .and_then(|r| r.strip_suffix(')'))
    else {
        return;
    };
    let parts: Vec<&str> = inside.split(';').map(str::trim).collect();
    let [init, condition, step] = parts[..] else {
        return;
    };
    let index = ["let ", "var ", "int ", "long ", "size_t ", "auto "]
        .iter()
        .find_map(|k| init.strip_prefix(k))
        .and_then(|r| r.strip_suffix("= 0").or_else(|| r.strip_suffix("=0")))
        .map(str::trim);
    let Some(index) = index.filter(|i| identifier(i)) else {
        return;
    };
    let steps = [
        format!("{index}++"),
        format!("++{index}"),
        format!("{index} += 1"),
    ];
    if !steps.iter().any(|s| s == step) {
        return;
    }
    let Some(bound) = condition
        .strip_prefix(index)
        .map(str::trim_start)
        .and_then(|r| r.strip_prefix('<'))
        .filter(|r| !r.starts_with('='))
        .map(str::trim)
    else {
        return;
    };
    let (collection, access) = if let Some(c) = bound
        .strip_suffix(".length")
        .filter(|_| !matches!(language, "cs" | "cpp"))
    {
        (c, format!("{c}[{index}]"))
    } else if let Some(c) = bound.strip_suffix(".size()").filter(|_| language == "java") {
        (c, format!("{c}.get({index})"))
    } else if let Some(c) = bound.strip_suffix(".size()").filter(|_| language == "cpp") {
        (c, format!("{c}[{index}]"))
    } else if let Some(c) = bound
        .strip_suffix(".Length")
        .or_else(|| bound.strip_suffix(".Count"))
        .filter(|_| language == "cs")
    {
        (c, format!("{c}[{index}]"))
    } else {
        return;
    };
    if collection.is_empty() || collection.contains(['(', ' ']) {
        return;
    }
    let open = line.start + content.rfind('{').expect("a brace");
    let Some(close) = matching_close(text, open, language) else {
        return;
    };
    let body = &text[open + 1..close];
    let mut element = element_name(collection);
    if has_word(body, &element) {
        element = "element".to_string();
        if has_word(body, &element) {
            return;
        }
    }
    let replaced = body.replace(&access, &element);
    // The index used for anything else: the loop needs it.
    if has_word(&replaced, index) {
        return;
    }
    let indent = indent_of(content);
    let head = match language {
        "java" => format!("for (var {element} : {collection}) {{"),
        "cs" => format!("foreach (var {element} in {collection}) {{"),
        "cpp" => format!("for (auto& {element} : {collection}) {{"),
        _ => format!("for (const {element} of {collection}) {{"),
    };
    found.push(fix(
        tr!("intention_for_each").to_string(),
        line.start..close,
        format!("{indent}{head}{replaced}"),
    ));
}

/// The line that opens the function around the line starting at `from`, where `async` goes on
/// it, and whether it is `async` already.
pub(super) fn enclosing_function(text: &str, from: usize) -> Option<(Range<usize>, usize, bool)> {
    let mut closed = 0usize;
    let mut at = from;
    loop {
        let brace = text[..at].rfind(['{', '}'])?;
        at = brace;
        if text[brace..].starts_with('}') {
            closed += 1;
            continue;
        }
        if closed > 0 {
            closed -= 1;
            continue;
        }
        // The block still open around: a function's, or one inside it.
        let head = line_range(text, brace);
        let content = &text[head.clone()];
        let trimmed = content.trim_start();
        let first = trimmed.split(|c: char| !is_word(c)).next().unwrap_or("");
        const BLOCKS: [&str; 9] = [
            "if", "else", "for", "while", "do", "try", "catch", "finally", "switch",
        ];
        if first == "class" || first == "interface" {
            return None;
        }
        if BLOCKS.contains(&first) || trimmed.starts_with('}') {
            continue;
        }
        let is_async = has_word(content, "async");
        let offset = head.start + content.len() - trimmed.len();
        let place = if let Some(f) = content.find("function") {
            head.start + f
        } else if let Some(arrow) = content.find("=>") {
            // Before the parameters of the arrow.
            let before = content[..arrow].trim_end();
            if before.ends_with(')') {
                matching_open(text, head.start + before.len() - 1, "js")?
            } else {
                let name = before.trim_end_matches(|c: char| is_word(c) || c == '$');
                head.start + name.len()
            }
        } else if content.trim_end().ends_with(") {") {
            // A method: before its name, after `static` and the like.
            let mut place = offset;
            for word in ["public ", "private ", "protected ", "static ", "override "] {
                if text[place..].starts_with(word) {
                    place += word.len();
                }
            }
            place
        } else {
            continue;
        };
        return Some((head, place, is_async));
    }
}

/// `const x = load();` becomes `const x = await load();`, and the function around gets `async`.
fn add_await(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let trimmed = content.trim();
    let Some(statement) = trimmed.strip_suffix(';') else {
        return;
    };
    let call_start = if let Some(rest) = statement.strip_prefix("return ") {
        statement.len() - rest.len()
    } else if let Some((left, _)) = statement.split_once(" = ")
        && ["const ", "let ", "var "]
            .iter()
            .any(|k| left.starts_with(k))
    {
        left.len() + 3
    } else {
        0
    };
    let call = statement[call_start..].trim();
    let tokens = tokens(call, "js");
    if tokens.first().map(|t| t.kind) != Some(Kind::Word)
        || tokens.last().map(|t| t.kind) != Some(Kind::Close(')'))
        || !top_operators(&tokens).is_empty()
        || stops_at_top(&tokens)
        || ["await", "new", "function", "super", "console"].contains(&of(call, &tokens[0]))
    {
        return;
    }
    let start = line.start + indent_of(content).len();
    let Some((_, place, is_async)) = enclosing_function(text, start) else {
        return;
    };
    let at = start + call_start;
    let mut edits = vec![TextEdit {
        range: at..at,
        new_text: "await ".to_string(),
    }];
    if !is_async {
        edits.push(TextEdit {
            range: place..place,
            new_text: "async ".to_string(),
        });
    }
    found.push(QuickFix {
        title: tr!("intention_add_await").to_string(),
        edits,
    });
}

/// The function that opens on this line, not `async` yet, becomes `async`.
fn make_async(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    if !content.trim_end().ends_with('{')
        || has_word(content, "async")
        || !(has_word(content, "function") || content.contains("=>"))
    {
        return;
    }
    // The function whose `{` ends this line: seen from just after it.
    let Some((head, place, _)) = enclosing_function(text, line.start + content.trim_end().len())
    else {
        return;
    };
    if head != *line {
        return;
    }
    found.push(fix(
        tr!("intention_make_async").to_string(),
        place..place,
        "async ".to_string(),
    ));
}

/// In Rust, `return x;` becomes `return Some(x);` or `return Ok(x);`, and so does the value at
/// the end of a block.
fn wrap_value(text: &str, line: &Range<usize>, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let trimmed = content.trim();
    let (prefix, value, suffix) = if let Some(rest) = trimmed.strip_prefix("return ") {
        let Some(value) = rest.strip_suffix(';') else {
            return;
        };
        ("return ", value.trim(), ";")
    } else {
        // The value of a block: no `;`, `}` on the next line.
        let closes = next_line(text, line).is_some_and(|n| text[n].trim_start().starts_with('}'));
        const STATEMENTS: [&str; 10] = [
            "let ", "if ", "match ", "for ", "while ", "loop", "}", "//", "fn ", "else",
        ];
        if !closes
            || trimmed.ends_with([';', '{', '}', ',', '('])
            || STATEMENTS.iter().any(|s| trimmed.starts_with(s))
        {
            return;
        }
        ("", trimmed, "")
    };
    if value.is_empty() || value.starts_with("Some(") || value.starts_with("Ok(") {
        return;
    }
    for (title, wrapper) in [
        (tr!("intention_wrap_some"), "Some"),
        (tr!("intention_wrap_ok"), "Ok"),
    ] {
        found.push(fix(
            title.to_string(),
            line.clone(),
            format!("{indent}{prefix}{wrapper}({value}){suffix}"),
        ));
    }
}

/// In Rust, `.unwrap()` and `.expect("…")` become `?`.
fn question_mark(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let mut calls = Vec::new();
    for method in [".unwrap()", ".expect("] {
        for (i, _) in content.match_indices(method) {
            let end = if method == ".unwrap()" {
                Some(i + method.len())
            } else {
                matching_close(content, i + method.len() - 1, "rs").map(|c| c + 1)
            };
            if let Some(end) = end {
                calls.push(i..end);
            }
        }
    }
    let chosen = calls
        .iter()
        .find(|r| r.start <= column && column <= r.end)
        .or_else(|| (calls.len() == 1).then(|| &calls[0]));
    if let Some(range) = chosen {
        found.push(fix(
            tr!("intention_question_mark").to_string(),
            line.start + range.start..line.start + range.end,
            "?".to_string(),
        ));
    }
}

/// Whether a line is a one-line import of the language, and the key it sorts by.
pub(super) fn import_key(line: &str, language: &str) -> Option<String> {
    let trimmed = line.trim();
    match language {
        "rs" => trimmed
            .strip_prefix("use ")
            .filter(|_| trimmed.ends_with(';'))
            .map(str::to_string),
        // Static imports go after the others.
        "java" => trimmed
            .strip_prefix("import ")
            .filter(|_| trimmed.ends_with(';'))
            .map(|r| match r.strip_prefix("static ") {
                Some(rest) => format!("~{rest}"),
                None => r.to_string(),
            }),
        // `import x` before `from x import y`.
        "py" => {
            if let Some(rest) = trimmed.strip_prefix("import ") {
                Some(format!("0 {rest}"))
            } else {
                trimmed
                    .strip_prefix("from ")
                    .filter(|r| r.contains(" import ") && !r.ends_with('(') && !r.ends_with('\\'))
                    .map(|rest| format!("1 {rest}"))
            }
        }
        // By the module.
        _ if is_js(language) => {
            let body = trimmed.strip_prefix("import ")?.trim_end_matches(';');
            let quote = body.chars().last().filter(|q| matches!(q, '\'' | '"'))?;
            let open = body[..body.len() - 1].rfind(quote)?;
            let module = body[open + 1..body.len() - 1].to_lowercase();
            // The packages before the files of the project.
            let group = if module.starts_with('.') { 1 } else { 0 };
            Some(format!("{group} {module}"))
        }
        _ => None,
    }
}

/// The imports around the caret, one per line, in order.
fn sort_imports(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    if import_key(&text[line.clone()], language).is_none() {
        return;
    }
    let mut first = line.clone();
    while first.start > 0 {
        let previous = line_range(text, first.start - 1);
        if import_key(&text[previous.clone()], language).is_none() {
            break;
        }
        first = previous;
    }
    let mut last = line.clone();
    while last.end < text.len() {
        let next = line_range(text, last.end + 1);
        if import_key(&text[next.clone()], language).is_none() {
            break;
        }
        last = next;
    }
    let lines: Vec<&str> = text[first.start..last.end].lines().collect();
    let mut sorted = lines.clone();
    sorted.sort_by_key(|l| import_key(l, language).unwrap_or_default());
    sorted.dedup();
    if sorted == lines {
        return;
    }
    found.push(fix(
        tr!("intention_sort_imports").to_string(),
        first.start..last.end,
        sorted.join("\n"),
    ));
}

/// The line and the next one become one, when the next one goes on with the code of this one.
fn join_lines(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    if language.is_empty() || line.end >= text.len() {
        return;
    }
    let content = &text[line.clone()];
    let trimmed = content.trim_end();
    let next = line_range(text, line.end + 1);
    let next_content = &text[next.clone()];
    let following = next_content.trim();
    if trimmed.trim().is_empty() || following.is_empty() {
        return;
    }
    // A comment at the end: the next line would go in it.
    if tokens(content, language)
        .last()
        .is_none_or(|t| t.range.end < trimmed.len())
    {
        return;
    }
    const ENDS: [&str; 13] = [
        "(", "[", ",", "+", "-", "*", "&&", "||", "=", ".", "?", " and", " or",
    ];
    const STARTS: [&str; 10] = [".", ")", "]", "+ ", "- ", "* ", "&&", "||", "? ", ": "];
    let continues = ENDS.iter().any(|e| trimmed.ends_with(e))
        || STARTS.iter().any(|s| following.starts_with(s));
    if !continues || trimmed.ends_with("++") || trimmed.ends_with("--") {
        return;
    }
    let tight = trimmed.ends_with(['(', '[', '.']) || following.starts_with([')', ']', '.', ',']);
    let separator = if tight { "" } else { " " };
    let following_start = next.start + next_content.len() - next_content.trim_start().len();
    found.push(fix(
        tr!("intention_join_lines").to_string(),
        line.start + trimmed.len()..following_start,
        separator.to_string(),
    ));
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/code_tests.rs"]
mod tests;
