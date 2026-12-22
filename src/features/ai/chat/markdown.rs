//! The answers of the assistant are Markdown: their fenced code blocks are cut out of it, to be
//! drawn with buttons of their own (Copy, Insert at caret, Replace selection, Show diff, New
//! file), the text around them rendered as Markdown.

/// A piece of an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    /// Markdown without fenced code blocks.
    Text(String),
    /// A fenced code block: the first word of its info string, and its code without the last
    /// line break. `closed` is false while the answer is still coming and the fence not closed.
    Code {
        language: String,
        code: String,
        closed: bool,
    },
}

/// The opening fence of a line: its character, its length and its info string.
fn opening(line: &str) -> Option<(char, usize, &str)> {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let fence = rest.chars().next().filter(|c| *c == '`' || *c == '~')?;
    let length = rest.chars().take_while(|c| *c == fence).count();
    if length < 3 {
        return None;
    }
    let info = rest[length..].trim();
    // A backtick fence's info string has no backtick (it would be inline code).
    if fence == '`' && info.contains('`') {
        return None;
    }
    Some((fence, length, info))
}

/// Whether `line` closes a fence of `fence` characters at least `length` long.
fn closing(line: &str, fence: char, length: usize) -> bool {
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return false;
    }
    let rest = line.trim();
    rest.chars().all(|c| c == fence) && rest.chars().count() >= length
}

/// The answer cut into Markdown text and fenced code blocks, in order. Text that is only white
/// space is left out.
pub fn segments(markdown: &str) -> Vec<Segment> {
    let mut out = Vec::new();
    let mut text = String::new();
    // The open block: fence, length, language, code.
    let mut block: Option<(char, usize, String, String)> = None;
    let flush = |text: &mut String, out: &mut Vec<Segment>| {
        if !text.trim().is_empty() {
            out.push(Segment::Text(std::mem::take(text)));
        }
        text.clear();
    };
    for line in markdown.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\n', '\r']);
        match &mut block {
            Some((fence, length, language, code)) => {
                if closing(bare, *fence, *length) {
                    let mut code = std::mem::take(code);
                    if code.ends_with('\n') {
                        code.pop();
                        if code.ends_with('\r') {
                            code.pop();
                        }
                    }
                    out.push(Segment::Code {
                        language: std::mem::take(language),
                        code,
                        closed: true,
                    });
                    block = None;
                } else {
                    code.push_str(line);
                }
            }
            None => match opening(bare) {
                Some((fence, length, info)) => {
                    flush(&mut text, &mut out);
                    let language = info.split_whitespace().next().unwrap_or("").to_string();
                    block = Some((fence, length, language, String::new()));
                }
                None => text.push_str(line),
            },
        }
    }
    flush(&mut text, &mut out);
    if let Some((_, _, language, mut code)) = block {
        if code.ends_with('\n') {
            code.pop();
        }
        out.push(Segment::Code {
            language,
            code,
            closed: false,
        });
    }
    out
}

/// The fenced code blocks of an answer: their language and their code.
#[cfg_attr(not(test), allow(dead_code))]
pub fn code_blocks(markdown: &str) -> Vec<(String, String)> {
    segments(markdown)
        .into_iter()
        .filter_map(|s| match s {
            Segment::Code { language, code, .. } => Some((language, code)),
            Segment::Text(_) => None,
        })
        .collect()
}

/// The extension of a file for the language of a code block, for New file.
pub fn extension(language: &str) -> &'static str {
    match language.to_ascii_lowercase().as_str() {
        "rust" | "rs" => "rs",
        "python" | "py" => "py",
        "javascript" | "js" | "node" => "js",
        "jsx" => "jsx",
        "typescript" | "ts" => "ts",
        "tsx" => "tsx",
        "java" => "java",
        "kotlin" | "kt" => "kt",
        "go" | "golang" => "go",
        "c" | "h" => "c",
        "cpp" | "c++" | "cxx" | "hpp" => "cpp",
        "csharp" | "c#" | "cs" => "cs",
        "html" => "html",
        "css" => "css",
        "scss" => "scss",
        "json" => "json",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "xml" => "xml",
        "sql" => "sql",
        "sh" | "bash" | "shell" | "zsh" => "sh",
        "powershell" | "ps1" | "pwsh" => "ps1",
        "markdown" | "md" => "md",
        "dockerfile" | "docker" => "Dockerfile",
        _ => "txt",
    }
}

/// The name New file offers for a code block.
pub fn suggested_name(language: &str) -> String {
    match extension(language) {
        "Dockerfile" => "Dockerfile".to_string(),
        ext => format!("new_file.{ext}"),
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/chat/markdown_tests.rs"]
mod tests;
