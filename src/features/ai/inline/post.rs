//! The answer of a model made into a suggestion: no Markdown fence nor chatter around the code,
//! no echo of the line already written, nothing that repeats the text after the caret, ten lines
//! at most, indented as the line of the caret. Pure functions, run on the thread of the request.

/// Lines of a suggestion at most.
pub const MAX_LINES: usize = 10;

/// The suggestion to show for `raw`, the answer of the model, when the caret has `line_before`
/// before it on its line and `suffix` after it. None when nothing is left to suggest.
pub fn clean(raw: &str, line_before: &str, suffix: &str) -> Option<String> {
    let raw = raw.replace("\r\n", "\n");
    let code = strip_fences(&raw);
    let code = strip_chatter(code);
    let code = strip_echo(code, line_before);
    let code = limit(code);
    let code = strip_overlap(&code, suffix);
    let code = reindent(code, indent_of(line_before));
    (!code.trim().is_empty()).then_some(code)
}

/// Whether a line is a sentence of a chat answer rather than code: "Here is the code:".
fn is_chatter(line: &str) -> bool {
    let line = line.trim();
    let lower = line.to_lowercase();
    const OPENINGS: [&str; 8] = [
        "here is",
        "here's",
        "sure",
        "certainly",
        "of course",
        "the completion",
        "completion:",
        "this code",
    ];
    OPENINGS.iter().any(|o| lower.starts_with(o)) && !line.contains(['{', '(', '=', ';'])
}

/// The code of the first fenced block, when the answer is one (`` ```rust ``…`` ``` ``), maybe
/// after a sentence that introduces it.
fn strip_fences(raw: &str) -> &str {
    let mut offset = 0;
    for line in raw.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            let body = &raw[offset + line.len()..];
            let end = body
                .match_indices("```")
                .find(|(at, _)| *at == 0 || body.as_bytes()[at - 1] == b'\n')
                .map_or(body.len(), |(at, _)| at);
            return body[..end].strip_suffix('\n').unwrap_or(&body[..end]);
        }
        // Only blank lines and chatter may come before the fence: else it is code.
        if !trimmed.is_empty() && !is_chatter(trimmed) {
            return raw;
        }
        offset += line.len();
    }
    raw
}

/// The answer without a first sentence of chat before the code.
fn strip_chatter(code: &str) -> &str {
    match code.split_once('\n') {
        Some((first, rest)) if is_chatter(first) => rest.trim_start_matches('\n'),
        _ => code,
    }
}

/// The answer without the line before the caret, when the model wrote it again.
fn strip_echo<'a>(code: &'a str, line_before: &str) -> &'a str {
    // A blank line: the model may write its indentation again.
    if line_before.trim().is_empty() {
        return code.strip_prefix(line_before).unwrap_or(code);
    }
    // A line that says too little to tell an echo from a coincidence (`a` then `a_value`).
    let written = line_before.trim_start();
    if written.trim().len() < 2 {
        return code;
    }
    if let Some(rest) = code.strip_prefix(line_before) {
        return rest;
    }
    // The line again, without its indentation.
    code.trim_start_matches([' ', '\t'])
        .strip_prefix(written)
        .unwrap_or(code)
}

/// The first [`MAX_LINES`] lines, without the blanks at their ends.
fn limit(code: &str) -> String {
    let lines: Vec<&str> = code
        .split('\n')
        .take(MAX_LINES)
        .map(|l| l.trim_end_matches([' ', '\t', '\r']))
        .collect();
    let joined = lines.join("\n");
    joined.trim_end().to_string()
}

/// The suggestion without its end when that is the start of the text after the caret: the
/// closing bracket typed already, the lines that follow.
fn strip_overlap(code: &str, suffix: &str) -> String {
    let mut best = 0;
    for (at, c) in suffix.char_indices() {
        let end = at + c.len_utf8();
        if end > code.len() {
            break;
        }
        if code.ends_with(&suffix[..end]) {
            best = end;
        }
    }
    code[..code.len() - best]
        .trim_end_matches([' ', '\t'])
        .to_string()
}

/// The blanks a line starts with.
fn indent_of(line: &str) -> &str {
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The lines after the first one indented at least as the line of the caret: a model that
/// answered from column 0 is moved under it.
fn reindent(code: String, indent: &str) -> String {
    let Some((first, rest)) = code.split_once('\n') else {
        return code;
    };
    let least = rest
        .split('\n')
        .filter(|l| !l.trim().is_empty())
        .map(|l| indent_of(l).len())
        .min();
    let Some(least) = least.filter(|&least| least < indent.len()) else {
        return code;
    };
    let add = &indent[least..];
    let mut out = first.to_string();
    for line in rest.split('\n') {
        out.push('\n');
        if !line.trim().is_empty() {
            out.push_str(add);
        }
        out.push_str(line);
    }
    out
}

/// What is left of `suggestion` once `typed` was typed over its start; none when the user typed
/// something else, or all of it.
pub fn remaining<'a>(suggestion: &'a str, typed: &str) -> Option<&'a str> {
    suggestion
        .strip_prefix(typed)
        .filter(|rest| !rest.is_empty())
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// The bytes of the next word of `s`, for Accept Word: the blanks before it (line breaks
/// included), then a run of letters and digits or a run of other signs.
pub fn word_len(s: &str) -> usize {
    let mut chars = s.char_indices().peekable();
    let mut end = 0;
    while let Some(&(at, c)) = chars.peek() {
        if !c.is_whitespace() {
            break;
        }
        end = at + c.len_utf8();
        chars.next();
    }
    if let Some(&(_, first)) = chars.peek() {
        let word = is_word(first);
        while let Some(&(at, c)) = chars.peek() {
            if c.is_whitespace() || is_word(c) != word {
                break;
            }
            end = at + c.len_utf8();
            chars.next();
        }
    }
    end
}

#[cfg(test)]
#[path = "../../../../test/features/ai/inline/post_tests.rs"]
mod tests;
