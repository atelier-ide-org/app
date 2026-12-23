//! What the assistant is told: the system prompt of a conversation, with the context the user
//! attached (the current file, the selection, files added with `@`, the problems of the file),
//! and the prompts of the AI actions (Explain code, Find problems…) with the code they act on.
//!
//! The system prompt starts with the same text whatever is attached and lists the attachments in
//! a fixed order, so that providers that cache prompts find the same prefix from one message to
//! the next.

use std::ops::Range;

/// The most characters of one attachment sent: a bigger file is cut, and the model told.
pub const MAX_ATTACHMENT: usize = 100_000;

/// What an attachment is, in the order the system prompt lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum AttachmentKind {
    /// The file of the active editor.
    File,
    /// A file added with `@`.
    Added,
    /// The selection of the active editor.
    Selection,
    /// The problems of the file of the active editor.
    Problems,
}

/// Context attached to a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attachment {
    pub kind: AttachmentKind,
    /// The path from the root of the project, with `/`.
    pub path: String,
    /// As `project::language` names it.
    pub language: String,
    /// 1-based first and last lines, for a selection.
    pub lines: Option<(usize, usize)>,
    pub content: String,
}

/// The first `max` characters of `text`, with a note when it was cut.
pub fn truncate(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        None => text.to_string(),
        Some((at, _)) => format!(
            "{}\n[… cut: {} more characters not shown]",
            &text[..at],
            text[at..].chars().count()
        ),
    }
}

/// The instructions every conversation starts with: the same for every message, whatever the
/// project.
const INSTRUCTIONS: &str = "You are the AI assistant of Atelier, an IDE. You run inside the \
IDE, in a tool window next to the user's code, and the user may attach files, the selection of \
the editor and the problems of a file to their messages.\n\
Answer in the language the user writes in. Be precise and brief.\n\
Put code in fenced code blocks that name their language after the opening fence. The user can \
copy a block, insert it at the caret, replace the selection with it, apply it to the current \
file after seeing a diff, or make a new file of it: when you change code, give the whole changed \
part (the whole selection, or the whole file when no part of it was selected), without \
ellipses.";

/// The system prompt: the instructions, the project, then what is attached, each with its path
/// and language, in a fixed order.
pub fn system_prompt(project: &str, attachments: &[Attachment]) -> String {
    let mut out = String::from(INSTRUCTIONS);
    out.push_str(&format!("\n\nThe project is \"{project}\"."));
    if attachments.is_empty() {
        return out;
    }
    let mut sorted: Vec<&Attachment> = attachments.iter().collect();
    sorted.sort_by(|a, b| (a.kind, &a.path, a.lines).cmp(&(b.kind, &b.path, b.lines)));
    out.push_str("\n\nThe user attached this context:");
    for a in sorted {
        let tag = match a.kind {
            AttachmentKind::File => "current_file",
            AttachmentKind::Added => "file",
            AttachmentKind::Selection => "selection",
            AttachmentKind::Problems => "problems",
        };
        let lines = a
            .lines
            .map(|(first, last)| format!(" lines=\"{first}-{last}\""))
            .unwrap_or_default();
        let language = match a.language.is_empty() {
            true => String::new(),
            false => format!(" language=\"{}\"", a.language),
        };
        out.push_str(&format!(
            "\n\n<{tag} path=\"{}\"{language}{lines}>\n{}\n</{tag}>",
            a.path,
            truncate(a.content.trim_end_matches('\n'), MAX_ATTACHMENT)
        ));
    }
    out
}

/// What the AI actions act on: the selection, else the function at the caret, else the lines
/// around it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    Selection,
    Function,
    Lines,
}

/// The code an AI action acts on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Code {
    pub path: String,
    pub language: String,
    pub text: String,
    /// 1-based first and last lines.
    pub lines: (usize, usize),
    pub scope: Scope,
}

/// The 1-based lines of a range of bytes of `text`.
pub fn lines_of(text: &str, range: &Range<usize>) -> (usize, usize) {
    let line = |at: usize| text[..at.min(text.len())].matches('\n').count() + 1;
    let end = range.end.max(range.start);
    // A range that ends at the start of a line does not take that line.
    let last = if end > range.start && text[..end.min(text.len())].ends_with('\n') {
        line(end) - 1
    } else {
        line(end)
    };
    (line(range.start), last.max(line(range.start)))
}

/// The lines around `at`: `around` lines before and after its own.
fn lines_around(text: &str, at: usize, around: usize) -> Range<usize> {
    let at = at.min(text.len());
    let mut start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    for _ in 0..around {
        if start == 0 {
            break;
        }
        start = text[..start - 1].rfind('\n').map_or(0, |i| i + 1);
    }
    let mut end = text[at..].find('\n').map_or(text.len(), |i| at + i);
    for _ in 0..around {
        if end >= text.len() {
            break;
        }
        end = text[end + 1..]
            .find('\n')
            .map_or(text.len(), |i| end + 1 + i);
    }
    start..end
}

/// Whether the text before a `{` reads as the head of a function or method.
fn function_head(head: &str) -> bool {
    let head = head.trim();
    let first = head.split_whitespace().next().unwrap_or("");
    if matches!(
        first,
        "if" | "else"
            | "for"
            | "while"
            | "switch"
            | "match"
            | "loop"
            | "do"
            | "try"
            | "catch"
            | "}"
            | "struct"
            | "enum"
            | "class"
            | "interface"
            | "impl"
            | "trait"
            | "mod"
            | "namespace"
            | "object"
    ) || head.starts_with("} else")
        || head.starts_with("} catch")
    {
        return false;
    }
    let words = [
        "fn ",
        "function",
        "func ",
        "def ",
        "fun ",
        "=>",
        "sub ",
        "procedure ",
    ];
    words.iter().any(|w| head.contains(w)) || (head.contains('(') && head.contains(')'))
}

/// The pairs of braces of `text` that hold `at`, the innermost first: strings and comments are
/// skipped.
fn enclosing_braces(text: &str, at: usize) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut open = Vec::new();
    let mut pairs = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i = text[i..].find('\n').map_or(bytes.len(), |n| i + n);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |n| i + 2 + n + 2);
                continue;
            }
            b'"' => {
                i += 1;
                while i < bytes.len() && bytes[i] != b'"' && bytes[i] != b'\n' {
                    if bytes[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'{' => open.push(i),
            b'}' => {
                if let Some(start) = open.pop()
                    && start < at
                    && at <= i
                {
                    pairs.push((start, i));
                }
            }
            _ => {}
        }
        i += 1;
    }
    // Closed in the order inner blocks close first: the innermost is first already.
    pairs
}

/// The function or method around `at`, from the start of its head to the end of the line of its
/// end: found by its braces, or for Python by its indentation. None outside any.
pub fn enclosing_function(text: &str, language: &str, at: usize) -> Option<Range<usize>> {
    let at = at.min(text.len());
    let line_start = |i: usize| text[..i].rfind('\n').map_or(0, |n| n + 1);
    let line_end = |i: usize| text[i..].find('\n').map_or(text.len(), |n| i + n);
    if language == "python" {
        return python_function(text, at);
    }
    for (open, close) in enclosing_braces(text, at) {
        // The head: the line of the brace, and the lines before it up to the one that starts it
        // (parameters on several lines, a brace on a line of its own).
        let mut start = line_start(open);
        let mut head = text[start..open].to_string();
        for _ in 0..4 {
            if function_head(&head) || start == 0 {
                break;
            }
            let previous = line_start(start - 1);
            let line = text[previous..start].trim();
            if line.is_empty() || line.ends_with(';') || line.ends_with('}') {
                break;
            }
            head = format!("{}{head}", &text[previous..start]);
            start = previous;
        }
        if function_head(&head) {
            return Some(start..line_end(close));
        }
    }
    None
}

/// A Python function: the nearest `def` above `at` less indented than the line of `at`, to the
/// last line more indented than it.
fn python_function(text: &str, at: usize) -> Option<Range<usize>> {
    let indent = |line: &str| line.len() - line.trim_start().len();
    let mut offset = 0;
    let lines: Vec<(usize, &str)> = text
        .split_inclusive('\n')
        .map(|l| {
            let start = offset;
            offset += l.len();
            (start, l.trim_end_matches(['\n', '\r']))
        })
        .collect();
    let current = lines
        .iter()
        .rposition(|(start, _)| *start <= at)
        .unwrap_or(0);
    let current_indent = lines.get(current).map_or(0, |(_, l)| {
        if l.trim().is_empty() {
            usize::MAX
        } else {
            indent(l)
        }
    });
    let head = (0..=current).rev().find(|&i| {
        let line = lines[i].1;
        let trimmed = line.trim_start();
        (trimmed.starts_with("def ") || trimmed.starts_with("async def "))
            && (i == current || indent(line) < current_indent)
    })?;
    let head_indent = indent(lines[head].1);
    let mut last = head;
    for (i, (_, line)) in lines.iter().enumerate().skip(head + 1) {
        if line.trim().is_empty() {
            continue;
        }
        if indent(line) <= head_indent {
            break;
        }
        last = i;
    }
    if last < current && !lines[current].1.trim().is_empty() {
        return None;
    }
    let (start, _) = lines[head];
    let (last_start, last_line) = lines[last];
    Some(start..last_start + last_line.len())
}

/// The code an AI action acts on: the selection, else the function at the caret, else the ten
/// lines around it.
pub fn pick(text: &str, language: &str, selection: Range<usize>) -> (Range<usize>, Scope) {
    if selection.end > selection.start && !text[selection.clone()].trim().is_empty() {
        return (selection, Scope::Selection);
    }
    match enclosing_function(text, language, selection.start) {
        Some(range) => (range, Scope::Function),
        None => (lines_around(text, selection.start, 10), Scope::Lines),
    }
}

/// The AI actions of the editor menu and of Find Action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Explain,
    FindProblems,
    Refactor,
    Document,
    Tests,
    Fix,
    Translate,
}

impl Action {
    pub const ALL: [Action; 7] = [
        Action::Explain,
        Action::FindProblems,
        Action::Refactor,
        Action::Document,
        Action::Tests,
        Action::Fix,
        Action::Translate,
    ];

    /// The id of its command, and of its action in the keymap.
    pub fn id(self) -> &'static str {
        match self {
            Action::Explain => "ai.explain",
            Action::FindProblems => "ai.find_problems",
            Action::Refactor => "ai.refactor",
            Action::Document => "ai.document",
            Action::Tests => "ai.tests",
            Action::Fix => "ai.fix",
            Action::Translate => "ai.translate",
        }
    }

    pub fn from_id(id: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::Explain => tr!("ai_chat.explain_code"),
            Action::FindProblems => tr!("ai_chat.find_problems"),
            Action::Refactor => tr!("ai_chat.refactor_improve"),
            Action::Document => tr!("ai_chat.write_documentation"),
            Action::Tests => tr!("ai_chat.generate_tests"),
            Action::Fix => tr!("ai_chat.fix_with_ai"),
            Action::Translate => tr!("ai_chat.translate_language"),
        }
    }

    /// What the model is asked, before the code.
    fn instruction(self, target: Option<&str>) -> String {
        match self {
            Action::Explain => tr!("ai_chat.prompt_explain").to_string(),
            Action::FindProblems => tr!("ai_chat.prompt_find_problems").to_string(),
            Action::Refactor => tr!("ai_chat.prompt_refactor").to_string(),
            Action::Document => tr!("ai_chat.prompt_document").to_string(),
            Action::Tests => tr!("ai_chat.prompt_tests").to_string(),
            Action::Fix => tr!("ai_chat.prompt_fix").to_string(),
            Action::Translate => {
                trf!("ai_chat.prompt_translate", language = target.unwrap_or("?"))
            }
        }
    }
}

/// The message an AI action sends: what it asks, where the code is, the code, and for Fix with
/// AI the problems reported in it.
pub fn action_prompt(
    action: Action,
    code: &Code,
    problems: &[String],
    target: Option<&str>,
) -> String {
    let mut out = action.instruction(target);
    let (first, last) = code.lines;
    let place = match first == last {
        true => trf!("ai_chat.code_place_line", path = code.path, line = first),
        false => trf!(
            "ai_chat.code_place_lines",
            path = code.path,
            first = first,
            last = last
        ),
    };
    out.push_str(&format!("\n\n{place}\n\n```{}\n", code.language));
    out.push_str(code.text.trim_end_matches('\n'));
    out.push_str("\n```");
    if !problems.is_empty() {
        out.push_str(&format!("\n\n{}", tr!("ai_chat.problems_reported")));
        for problem in problems {
            out.push_str(&format!("\n- {problem}"));
        }
    }
    out
}

/// A problem as a line of a prompt: `line 12: error: message (source)`.
pub fn problem_line(problem: &crate::plugins::builtin::Problem) -> String {
    let severity = match problem.severity {
        1 => "error",
        2 => "warning",
        3 => "information",
        _ => "hint",
    };
    let source = match problem.source.is_empty() {
        true => String::new(),
        false => format!(" ({})", problem.source),
    };
    format!(
        "line {}: {severity}: {}{source}",
        problem.line + 1,
        problem.message
    )
}

#[cfg(test)]
#[path = "../../../../test/features/ai/chat/prompt_tests.rs"]
mod tests;
