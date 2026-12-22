//! The intentions on conditions: flip the operands of a comparison, De Morgan's law, invert an
//! `if`, merge or split nested `if`s, `else { if … }` into `else if`, return the condition
//! instead of `true` and `false`, take off an `else` after a `return`.

use super::syntax::{
    If, Kind, dedent_after_first, if_around, if_from, indent_after_first, indent_of,
    matching_close, negate, operands, paren_condition, paren_if, precedence, py_if, scan_left,
    scan_right, shift, split_top, tokens,
};
use super::{INDENT, fix, line_range};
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
    flip(text, line, column, language, found);
    de_morgan(text, line, column, language, found);
    if language == "py" {
        py_intentions(text, line, column, found);
        return;
    }
    if paren_condition(language).is_none() {
        return;
    }
    invert_if(text, line, language, found);
    merge_ifs(text, line, language, found);
    split_if(text, line, column, language, found);
    merge_else_if(text, line, language, found);
    return_condition(text, line, language, found);
    remove_else(text, line, language, found);
}

/// The binary operator token under the caret.
fn operator_at(tokens: &[super::syntax::Token], column: usize) -> Option<(usize, &'static str)> {
    tokens.iter().enumerate().find_map(|(k, t)| match t.kind {
        Kind::Op(op) if t.range.start <= column && column <= t.range.end => Some((k, op)),
        _ => None,
    })
}

/// `a == b` becomes `b == a`, `a < b` becomes `b > a`, `a && b` becomes `b && a`.
fn flip(text: &str, line: &Range<usize>, column: usize, language: &str, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let tokens = tokens(content, language);
    let Some((at, op)) = operator_at(&tokens, column) else {
        return;
    };
    let mirrored = match op {
        "==" | "!=" | "===" | "!==" | "&&" | "||" | "and" | "or" => op,
        "<" => ">",
        ">" => "<",
        "<=" => ">=",
        ">=" => "<=",
        _ => return,
    };
    // `<` and `>` of a generic type are no comparison: an operator has blanks round it.
    let range = &tokens[at].range;
    if !content[..range.start].ends_with(' ') || !content[range.end..].starts_with(' ') {
        return;
    }
    let Some((left, right)) = operands(&tokens, at) else {
        return;
    };
    found.push(fix(
        format!("{} '{op}'", tr!("intention_flip")),
        line.start + left.start..line.start + right.end,
        format!("{} {mirrored} {}", &content[right], &content[left]),
    ));
}

/// `a && b` becomes `!(!a || !b)`, and `!(a || b)` becomes `!a && !b`.
fn de_morgan(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    if language == "py" || language.is_empty() {
        return;
    }
    let content = &text[line.clone()];
    let tokens = tokens(content, language);
    let Some((at, op)) = operator_at(&tokens, column) else {
        return;
    };
    let dual = match op {
        "&&" => "||",
        "||" => "&&",
        _ => return,
    };
    let p = precedence(op).expect("a logical operator");
    let dp = precedence(dual).expect("a logical operator");
    let (Some(first), Some(last)) = (
        scan_left(&tokens, at, |q| q < p),
        scan_right(&tokens, at, |q| q < p),
    ) else {
        return;
    };
    let negated: Vec<String> = split_top(&tokens, first, last, op)
        .into_iter()
        .map(|part| paren_if(&negate(&content[part], language), dp, language))
        .collect();
    let joined = negated.join(&format!(" {dual} "));
    let whole = tokens[first].range.start..tokens[last].range.end;
    // Already in `!( … )`: the negation goes.
    let wrapped = first >= 2
        && tokens[first - 1].kind == Kind::Open('(')
        && &content[tokens[first - 2].range.clone()] == "!"
        && tokens.get(last + 1).map(|t| t.kind) == Some(Kind::Close(')'));
    let (range, new_text) = if wrapped {
        let outside = tokens[first - 2].range.start..tokens[last + 1].range.end;
        let before = first.checked_sub(3).map(|k| tokens[k].kind);
        let after = tokens.get(last + 2).map(|t| t.kind);
        let bound = |kind: Option<Kind>| matches!(kind, Some(Kind::Op(_)));
        if bound(before) || bound(after) {
            (outside, format!("({joined})"))
        } else {
            (outside, joined)
        }
    } else {
        (whole, format!("!({joined})"))
    };
    found.push(fix(
        tr!("intention_de_morgan").to_string(),
        line.start + range.start..line.start + range.end,
        new_text,
    ));
}

/// The text between `if` and the condition, and between the condition and `{`.
fn head_parts<'a>(text: &'a str, found: &If) -> (&'a str, &'a str) {
    (
        &text[found.start..found.condition.start],
        &text[found.condition.end..found.then_open],
    )
}

/// `if (a) {x} else {y}` becomes `if (!a) {y} else {x}`.
fn invert_if(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let Some(st) = if_around(text, line, language) else {
        return;
    };
    let Some((keyword, open, close)) = st.otherwise else {
        return;
    };
    let (head, middle) = head_parts(text, &st);
    let negated = negate(&text[st.condition.clone()], language);
    let then_inner = &text[st.then_open + 1..st.then_close];
    let else_inner = &text[open + 1..close];
    let between = &text[st.then_close + 1..keyword];
    found.push(fix(
        tr!("intention_invert_if").to_string(),
        st.start..close + 1,
        format!("{head}{negated}{middle}{{{else_inner}}}{between}else {{{then_inner}}}"),
    ));
}

/// The first line of a block, and its indentation.
pub(super) fn first_inner(text: &str, open: usize, close: usize) -> Option<(usize, Range<usize>)> {
    let inner = &text[open + 1..close];
    let lead = inner.len() - inner.trim_start().len();
    if lead == inner.len() {
        return None;
    }
    let at = open + 1 + lead;
    Some((at, line_range(text, at)))
}

/// `if (a) { if (b) {x} }` becomes `if (a && b) {x}`.
fn merge_ifs(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    if !content.trim_start().starts_with("if") {
        return;
    }
    let Some(outer) = if_around(text, line, language) else {
        return;
    };
    if outer.otherwise.is_some() || outer.else_if.is_some() {
        return;
    }
    let Some((at, inner_line)) = first_inner(text, outer.then_open, outer.then_close) else {
        return;
    };
    let Some(inner) = if_from(text, at, language) else {
        return;
    };
    if inner.otherwise.is_some()
        || inner.else_if.is_some()
        || !text[inner.then_close + 1..outer.then_close]
            .trim()
            .is_empty()
    {
        return;
    }
    let and = precedence("&&").expect("an operator");
    let first = paren_if(&text[outer.condition.clone()], and, language);
    let second = paren_if(&text[inner.condition.clone()], and, language);
    let (head, middle) = head_parts(text, &outer);
    let by = shift(indent_of(content), indent_of(&text[inner_line]));
    let body = dedent_after_first(&text[inner.then_open + 1..inner.then_close], &by);
    found.push(fix(
        tr!("intention_merge_ifs").to_string(),
        outer.start..outer.then_close + 1,
        format!("{head}{first} && {second}{middle}{{{body}}}"),
    ));
}

/// The lines of a block without the indentation of its `}`: from its `{` (left out) to the line
/// break before `}`.
pub(super) fn block_lines(text: &str, open: usize, close: usize) -> Option<&str> {
    let inner = &text[open + 1..close];
    let last = inner.rfind('\n')?;
    inner[last..].trim().is_empty().then(|| &inner[..last])
}

/// `if (a && b) {x}` becomes `if (a) { if (b) {x} }`, split at the `&&` of the caret.
fn split_if(
    text: &str,
    line: &Range<usize>,
    column: usize,
    language: &str,
    found: &mut Vec<QuickFix>,
) {
    let content = &text[line.clone()];
    let Some(st) = if_around(text, line, language) else {
        return;
    };
    if st.otherwise.is_some() || st.else_if.is_some() || st.start < line.start {
        return;
    }
    let condition = &text[st.condition.clone()];
    let tokens = tokens(condition, language);
    let at = line.start + column;
    let Some(k) = tokens.iter().position(|t| {
        let range = st.condition.start + t.range.start..st.condition.start + t.range.end;
        t.kind == Kind::Op("&&") && range.start <= at && at <= range.end
    }) else {
        return;
    };
    // Only at the top level, with no `||` there.
    if super::syntax::lowest_precedence(condition, language) != precedence("&&")
        || !super::syntax::top_operators(&tokens).contains(&k)
    {
        return;
    }
    let Some(lines) = block_lines(text, st.then_open, st.then_close) else {
        return;
    };
    let first = condition[..tokens[k].range.start].trim();
    let second = condition[tokens[k].range.end..].trim();
    let (head, middle) = head_parts(text, &st);
    let indent = indent_of(content);
    let body = indent_after_first(lines, INDENT);
    found.push(fix(
        tr!("intention_split_if").to_string(),
        st.start..st.then_close + 1,
        format!(
            "{head}{first}{middle}{{\n{indent}{INDENT}{head}{second}{middle}{{{body}\n{indent}{INDENT}}}\n{indent}}}"
        ),
    ));
}

/// `else { if (a) {x} }` becomes `else if (a) {x}`.
fn merge_else_if(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let trimmed = content.trim();
    if trimmed != "} else {" && trimmed != "else {" {
        return;
    }
    let keyword = line.start + content.find("else").expect("an else");
    let open = line.start + content.rfind('{').expect("a brace");
    let Some(close) = matching_close(text, open, language) else {
        return;
    };
    let Some((at, inner_line)) = first_inner(text, open, close) else {
        return;
    };
    if !text[at..].starts_with("if") {
        return;
    }
    let Some(end) = super::syntax::chain_end(text, at, language) else {
        return;
    };
    if !text[end..close].trim().is_empty() {
        return;
    }
    let by = shift(indent_of(content), indent_of(&text[inner_line]));
    found.push(fix(
        tr!("intention_merge_else_if").to_string(),
        keyword..close + 1,
        format!("else {}", dedent_after_first(&text[at..end], &by)),
    ));
}

/// The one statement of a block, trimmed.
pub(super) fn only_statement(text: &str, open: usize, close: usize) -> &str {
    text[open + 1..close].trim()
}

/// `if (a) { return true; } else { return false; }` becomes `return a;`.
fn return_condition(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let Some(st) = if_around(text, line, language) else {
        return;
    };
    if st.else_if.is_some() {
        return;
    }
    let condition = &text[st.condition.clone()];
    let then = only_statement(text, st.then_open, st.then_close);
    let value = |statement: &str| match statement {
        "return true;" => Some((true, true)),
        "return false;" => Some((false, true)),
        "true" if language == "rs" => Some((true, false)),
        "false" if language == "rs" => Some((false, false)),
        _ => None,
    };
    let Some((when, returns)) = value(then) else {
        return;
    };
    let (end, other) = match st.otherwise {
        Some((_, open, close)) => (close + 1, value(only_statement(text, open, close))),
        None if returns => {
            // `if (a) { return true; }` and `return false;` after it.
            let after = st.then_close + 1;
            let rest = &text[after..];
            let lead = rest.len() - rest.trim_start().len();
            let next = line_range(text, after + lead);
            let statement = text[after + lead..next.end].trim_end();
            (after + lead + statement.len(), value(statement))
        }
        None => return,
    };
    let Some((otherwise, other_returns)) = other else {
        return;
    };
    if otherwise == when || other_returns != returns {
        return;
    }
    let result = if when {
        condition.to_string()
    } else {
        negate(condition, language)
    };
    let new_text = if returns {
        format!("return {result};")
    } else {
        result
    };
    found.push(fix(
        tr!("intention_return_condition").to_string(),
        st.start..end,
        new_text,
    ));
}

/// `if (a) { return x; } else { y }` becomes `if (a) { return x; }` and `y` after it.
fn remove_else(text: &str, line: &Range<usize>, language: &str, found: &mut Vec<QuickFix>) {
    let Some(st) = if_around(text, line, language) else {
        return;
    };
    let Some((_, open, close)) = st.otherwise else {
        return;
    };
    let then = text[st.then_open + 1..st.then_close].trim();
    let last = then.lines().last().unwrap_or("").trim();
    let jumps = ["return", "throw ", "break", "continue"]
        .iter()
        .any(|k| last.starts_with(k));
    if !jumps {
        return;
    }
    let Some(lines) = block_lines(text, open, close) else {
        return;
    };
    let head = line_range(text, st.start);
    let Some((_, inner_line)) = first_inner(text, open, close) else {
        return;
    };
    let by = shift(indent_of(&text[head]), indent_of(&text[inner_line]));
    found.push(fix(
        tr!("intention_remove_else").to_string(),
        st.then_close + 1..close + 1,
        dedent_after_first(lines, &by),
    ));
}

/// The same intentions in Python, where blocks are indented.
fn py_intentions(text: &str, line: &Range<usize>, column: usize, found: &mut Vec<QuickFix>) {
    let content = &text[line.clone()];
    let indent = indent_of(content);
    let Some(st) = py_if(text, line) else {
        return;
    };
    let condition = &text[st.condition.clone()];
    let body = &text[st.body.clone()];
    // Invert the condition, the blocks swap.
    if let Some((_, other)) = &st.otherwise {
        found.push(fix(
            tr!("intention_invert_if").to_string(),
            st.start..other.end,
            format!(
                "if {}:\n{}\n{indent}else:\n{body}",
                negate(condition, "py"),
                &text[other.clone()]
            ),
        ));
    }
    // `if a:` with only `if b:` in it.
    if st.otherwise.is_none() {
        let inner_line = line_range(text, st.body.start);
        if let Some(inner) = py_if(text, &inner_line)
            && inner.otherwise.is_none()
            && inner.body.end == st.body.end
        {
            let by = shift(indent, indent_of(&text[inner_line.clone()]));
            let inner_body = dedent_after_first(&format!("\n{}", &text[inner.body.clone()]), &by);
            let and = precedence("and").expect("an operator");
            found.push(fix(
                tr!("intention_merge_ifs").to_string(),
                st.start..st.body.end,
                format!(
                    "if {} and {}:{inner_body}",
                    paren_if(condition, and, "py"),
                    paren_if(&text[inner.condition.clone()], and, "py")
                ),
            ));
        }
    }
    // Split at the `and` of the caret.
    let tokens = tokens(condition, "py");
    let at = line.start + column;
    if st.otherwise.is_none()
        && super::syntax::lowest_precedence(condition, "py") == precedence("and")
        && let Some(k) = super::syntax::top_operators(&tokens)
            .into_iter()
            .find(|&k| {
                let range = &tokens[k].range;
                tokens[k].kind == Kind::Op("and")
                    && st.condition.start + range.start <= at
                    && at <= st.condition.start + range.end
            })
    {
        let first = condition[..tokens[k].range.start].trim();
        let second = condition[tokens[k].range.end..].trim();
        let inner = indent_after_first(&format!("\n{body}"), INDENT);
        found.push(fix(
            tr!("intention_split_if").to_string(),
            st.start..st.body.end,
            format!("if {first}:\n{indent}{INDENT}if {second}:{inner}"),
        ));
    }
    // `return True` / `return False`.
    let value = |statement: &str| match statement.trim() {
        "return True" => Some(true),
        "return False" => Some(false),
        _ => None,
    };
    let Some(when) = value(body) else {
        return;
    };
    let other = match &st.otherwise {
        Some((_, block)) => value(&text[block.clone()]).map(|v| (v, block.end)),
        None => {
            let next = line_range(text, (st.body.end + 1).min(text.len()));
            let same = indent_of(&text[next.clone()]) == indent;
            (st.body.end < text.len() && same)
                .then(|| value(&text[next.clone()]).map(|v| (v, next.end)))
                .flatten()
        }
    };
    if let Some((otherwise, end)) = other
        && otherwise != when
    {
        let result = if when {
            condition.to_string()
        } else {
            negate(condition, "py")
        };
        found.push(fix(
            tr!("intention_return_condition").to_string(),
            st.start..end,
            format!("return {result}"),
        ));
    }
}

#[cfg(test)]
#[path = "../../../test/editor/intentions/logic_tests.rs"]
mod tests;
