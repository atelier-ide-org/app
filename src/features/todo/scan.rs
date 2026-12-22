//! Finding the TODO and FIXME comments of a file, and of every file of the project.
//!
//! As IntelliJ does, a TODO is a match of one of the patterns of Settings > Editor > TODO
//! ([`super::patterns`]; by default the word `todo` or `fixme`, any case) inside a comment: the comments are told apart from the code by the comment syntax of the language of
//! the file, guessed from its name, and strings are skipped. A file of no known language has no
//! TODO.

use regex::Regex;
use std::{
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

/// Files larger than this are not read, as for Find in Files.
const MAX_FILE: u64 = 2 * 1024 * 1024;

/// A TODO comment, for the list of the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Todo {
    /// 0-based line, and column and length in characters of the word the match starts with
    /// (`TODO`, `FIXME`).
    pub line: usize,
    pub column: usize,
    pub length: usize,
    /// The comment from that word to the end of its line or of the comment, trimmed.
    pub text: String,
    /// A `FIXME` rather than a `TODO`.
    pub fixme: bool,
}

/// How a language writes its comments and its strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Syntax {
    /// What starts a comment that runs to the end of the line.
    pub line: &'static [&'static str],
    /// What opens and closes a comment that may span lines.
    pub block: &'static [(&'static str, &'static str)],
    /// The quotes of the strings, whose text is not a comment.
    pub quotes: &'static [u8],
}

const C: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    quotes: b"\"'",
};
const JS: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    quotes: b"\"'`",
};
/// `'` starts lifetimes as well as characters: only `"` is a string.
const RUST: Syntax = Syntax {
    line: &["//"],
    block: &[("/*", "*/")],
    quotes: b"\"",
};
const CSS: Syntax = Syntax {
    line: &[],
    block: &[("/*", "*/")],
    quotes: b"\"'",
};
const HASH: Syntax = Syntax {
    line: &["#"],
    block: &[],
    quotes: b"\"'",
};
/// YAML, TOML and the configuration files, whose text often has apostrophes.
const HASH_CONFIG: Syntax = Syntax {
    line: &["#"],
    block: &[],
    quotes: b"\"",
};
const PHP: Syntax = Syntax {
    line: &["//", "#"],
    block: &[("/*", "*/")],
    quotes: b"\"'",
};
const RUBY: Syntax = Syntax {
    line: &["#"],
    block: &[("=begin", "=end")],
    quotes: b"\"'",
};
const POWERSHELL: Syntax = Syntax {
    line: &["#"],
    block: &[("<#", "#>")],
    quotes: b"\"'",
};
const SQL: Syntax = Syntax {
    line: &["--"],
    block: &[("/*", "*/")],
    quotes: b"'",
};
const LUA: Syntax = Syntax {
    line: &["--"],
    block: &[("--[[", "]]")],
    quotes: b"\"'",
};
const HASKELL: Syntax = Syntax {
    line: &["--"],
    block: &[("{-", "-}")],
    quotes: b"\"",
};
const MARKUP: Syntax = Syntax {
    line: &[],
    block: &[("<!--", "-->")],
    quotes: b"",
};
/// Vue and Svelte: a template with scripts and styles.
const COMPONENT: Syntax = Syntax {
    line: &["//"],
    block: &[("<!--", "-->"), ("/*", "*/")],
    quotes: b"\"",
};
const SEMICOLON: Syntax = Syntax {
    line: &[";"],
    block: &[],
    quotes: b"\"",
};
const INI: Syntax = Syntax {
    line: &[";", "#"],
    block: &[],
    quotes: b"\"",
};
const PERCENT: Syntax = Syntax {
    line: &["%"],
    block: &[],
    quotes: b"\"",
};
const BATCH: Syntax = Syntax {
    line: &["::", "REM ", "rem ", "@REM ", "@rem "],
    block: &[],
    quotes: b"\"",
};

/// The comment syntax of a file, by its name then its extension. None for a file whose
/// comments are not known (plain text, data).
pub fn syntax(path: &Path) -> Option<Syntax> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    match name.as_str() {
        "makefile" | "gnumakefile" | "cmakelists.txt" | "build" | "workspace" | ".gitignore"
        | ".dockerignore" | ".gitattributes" | ".editorconfig" | ".npmrc" => {
            return Some(HASH_CONFIG);
        }
        "rakefile" | "gemfile" | "podfile" => return Some(RUBY),
        "jenkinsfile" => return Some(C),
        _ if name == "dockerfile" || name.starts_with("dockerfile.") => return Some(HASH_CONFIG),
        _ if name == ".env" || name.starts_with(".env.") => return Some(HASH_CONFIG),
        _ => {}
    }
    let extension = name.rsplit_once('.')?.1;
    Some(match extension {
        "rs" => RUST,
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "tsx" | "mts" | "cts" | "go" | "dart" => JS,
        "c" | "h" | "cc" | "cpp" | "cxx" | "hpp" | "hh" | "cs" | "java" | "kt" | "kts"
        | "scala" | "sc" | "groovy" | "gradle" | "swift" | "m" | "mm" | "proto" | "zig" | "v"
        | "sv" | "jsonc" | "json5" | "hx" | "d" | "fs" | "fsx" | "glsl" | "hlsl" | "wgsl"
        | "sol" | "less" | "scss" | "styl" => C,
        "css" => CSS,
        "py" | "pyi" | "pyw" | "sh" | "bash" | "zsh" | "fish" | "pl" | "pm" | "r" | "jl" | "ex"
        | "exs" | "nim" | "cr" | "coffee" | "tcl" | "awk" | "cmake" | "mk" | "nix" | "tf"
        | "hcl" => HASH,
        "yaml" | "yml" | "toml" | "conf" | "cfg" | "properties" | "dockerfile" | "gitignore"
        | "env" => HASH_CONFIG,
        "rb" | "rake" | "gemspec" => RUBY,
        "php" => PHP,
        "ps1" | "psm1" | "psd1" => POWERSHELL,
        "sql" => SQL,
        "lua" => LUA,
        "hs" | "elm" => HASKELL,
        "html" | "htm" | "xhtml" | "xml" | "svg" | "xsd" | "xsl" | "fxml" | "md" | "markdown"
        | "vm" => MARKUP,
        "vue" | "svelte" | "astro" => COMPONENT,
        "lisp" | "lsp" | "el" | "clj" | "cljs" | "cljc" | "edn" | "scm" | "rkt" | "asm" | "s" => {
            SEMICOLON
        }
        "ini" => INI,
        "tex" | "sty" | "cls" | "erl" | "hrl" | "matlab" => PERCENT,
        "bat" | "cmd" => BATCH,
        _ => return None,
    })
}

/// The byte ranges of the comments of `text`, their markers left out.
pub fn comments(text: &str, syntax: Syntax) -> Vec<Range<usize>> {
    let bytes = text.as_bytes();
    let at = |i: usize, marker: &str| bytes[i..].starts_with(marker.as_bytes());
    let line_end = |i: usize| text[i..].find('\n').map_or(text.len(), |n| i + n);
    let mut spans = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if let Some((open, close)) = syntax.block.iter().find(|(open, _)| at(i, open)) {
            let start = i + open.len();
            let end = text[start..].find(close).map_or(text.len(), |n| start + n);
            spans.push(start..end);
            i = (end + close.len()).min(text.len());
            continue;
        }
        if let Some(marker) = syntax.line.iter().find(|m| at(i, m)) {
            // `$#` and `${#…}` of the shells are not comments.
            let word_start =
                !marker.starts_with('#') || i == 0 || !matches!(bytes[i - 1], b'$' | b'{' | b'\\');
            if word_start {
                let start = i + marker.len();
                let end = line_end(start);
                spans.push(start..end);
                i = end;
                continue;
            }
        }
        let byte = bytes[i];
        if syntax.quotes.contains(&byte) {
            // To the closing quote; only backquotes span lines.
            let mut j = i + 1;
            while j < bytes.len() {
                match bytes[j] {
                    b'\\' => j += 1,
                    b'\n' if byte != b'`' => break,
                    b if b == byte => break,
                    _ => {}
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        i += 1;
    }
    spans
}

/// The TODO comments of a file's text that `pattern` finds, one at most per line.
pub fn todos_matching(text: &str, syntax: Syntax, pattern: &Regex) -> Vec<Todo> {
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(i, _)| i + 1))
        .collect();
    let mut todos: Vec<Todo> = Vec::new();
    for span in comments(text, syntax) {
        for found in pattern.find_iter(&text[span.clone()]) {
            if found.as_str().trim().is_empty() {
                continue;
            }
            let start = span.start + found.start();
            let line = starts.partition_point(|&s| s <= start) - 1;
            if todos.last().is_some_and(|t| t.line == line) {
                continue;
            }
            let end = text[start..span.end]
                .find('\n')
                .map_or(span.end, |n| start + n);
            let word = leading_word(found.as_str());
            todos.push(Todo {
                line,
                column: text[starts[line]..start].chars().count(),
                length: word.chars().count(),
                text: text[start..end].trim().chars().take(300).collect(),
                fixme: word.eq_ignore_ascii_case("fixme"),
            });
        }
    }
    todos
}

/// The word a match starts with (`TODO` of `TODO: later`), shown in bold; up to its first
/// space when it starts with something else.
fn leading_word(found: &str) -> &str {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let end = match found.starts_with(word) {
        true => found.find(|c: char| !word(c)),
        false => found.find(char::is_whitespace),
    };
    &found[..end.unwrap_or(found.len())]
}

/// Whether the project scan looks at `path`: a file of the project, out of the folders searches
/// skip (`.git`, dependencies and build output), of a language whose comments are known.
pub fn scanned(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else {
        return false;
    };
    syntax(path).is_some()
        && !relative.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(|n| n == ".git" || crate::project::is_library(n))
        })
}

/// The TODO comments of a file on disk; empty for a large or binary file.
pub fn todos_of(path: &Path) -> Vec<Todo> {
    todos_of_matching(path, &super::patterns::regex())
}

fn todos_of_matching(path: &Path, pattern: &Regex) -> Vec<Todo> {
    let Some(syntax) = syntax(path) else {
        return Vec::new();
    };
    if !std::fs::metadata(path).is_ok_and(|m| m.len() <= MAX_FILE) {
        return Vec::new();
    }
    let Ok(bytes) = std::fs::read(path) else {
        return Vec::new();
    };
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&bytes);
    todos_matching(&text, syntax, pattern)
}

/// Looks for the TODO comments of every file of the project, through the walk of Find in Files
/// (it skips the same folders), reporting each file that has some. Stops when `cancel` is set.
pub fn scan_project(root: &Path, cancel: &AtomicBool, report: impl FnMut(PathBuf, Vec<Todo>)) {
    scan_project_matching(root, &super::patterns::regex(), cancel, report)
}

/// [`scan_project`] with these patterns.
pub fn scan_project_matching(
    root: &Path,
    pattern: &Regex,
    cancel: &AtomicBool,
    mut report: impl FnMut(PathBuf, Vec<Todo>),
) {
    crate::search::search_project(root, pattern, "", cancel, usize::MAX / 2, |hits| {
        if !scanned(root, &hits.path) {
            return;
        }
        let todos = todos_of_matching(&hits.path, pattern);
        if !todos.is_empty() {
            report(hits.path, todos);
        }
    });
}

#[cfg(test)]
#[path = "../../../test/features/todo/scan_tests.rs"]
mod tests;
