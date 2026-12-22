//! Spell checking of the prose in code: comments, strings and the text of Markdown files; and of
//! the names the code declares, word by word (`parseHttpRequest`, `MAX_SIZE`). The
//! dictionaries are Hunspell's (English and French, of LibreOffice, in `assets/dictionaries`); a
//! word is right when one of them knows it. The words the user adds are kept in
//! `dictionary.txt` of the data folder of Atelier, one per line.

use spellbook::Dictionary;
use std::{
    collections::HashSet,
    fs,
    ops::Range,
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

/// Words shorter than this are not checked.
const MIN_LENGTH: usize = 3;
/// Texts bigger than this are not checked.
pub const MAX_TEXT: usize = 1_500_000;
/// Typos reported at most for a document.
const MAX_TYPOS: usize = 400;

pub struct Checker {
    dictionaries: Vec<Dictionary>,
    user: Mutex<HashSet<String>>,
    user_file: Option<PathBuf>,
}

impl Checker {
    /// A checker over dictionaries given as (affixes, words); `user_file` keeps the added words.
    pub fn new(dictionaries: &[(&str, &str)], user_file: Option<PathBuf>) -> Self {
        let dictionaries = dictionaries
            .iter()
            .filter_map(|(aff, dic)| Dictionary::new(aff, dic).ok())
            .collect();
        let user = user_file
            .as_ref()
            .and_then(|f| fs::read_to_string(f).ok())
            .map(|text| {
                text.lines()
                    .map(|l| l.trim().to_lowercase())
                    .filter(|l| !l.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            dictionaries,
            user: Mutex::new(user),
            user_file,
        }
    }

    pub fn is_correct(&self, word: &str) -> bool {
        if self
            .user
            .lock()
            .is_ok_and(|user| user.contains(&word.to_lowercase()))
        {
            return true;
        }
        self.dictionaries.iter().any(|d| d.check(word))
    }

    /// The words that look like `word`, the best first.
    pub fn suggestions(&self, word: &str) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for dictionary in &self.dictionaries {
            let mut list = Vec::new();
            dictionary.suggest(word, &mut list);
            for suggestion in list.into_iter().take(4) {
                if !found.contains(&suggestion) {
                    found.push(suggestion);
                }
            }
        }
        found.truncate(6);
        found
    }

    /// Adds a word to the dictionary of the user.
    pub fn add(&self, word: &str) {
        let word = word.trim().to_lowercase();
        if word.is_empty() {
            return;
        }
        let Ok(mut user) = self.user.lock() else {
            return;
        };
        if user.insert(word)
            && let Some(file) = &self.user_file
        {
            let mut words: Vec<&String> = user.iter().collect();
            words.sort();
            let text: String = words.iter().map(|w| format!("{w}\n")).collect();
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(file, text);
        }
    }
}

/// A dictionary file of `assets/dictionaries`, in the program.
macro_rules! embedded {
    ($path:literal) => {
        include_str!($path)
    };
}

static CHECKER: OnceLock<Arc<Checker>> = OnceLock::new();
static LOADING: AtomicBool = AtomicBool::new(false);

/// The checker once its dictionaries are read; the reading starts at the first call, on a thread
/// of its own, and the answer is None until it is done.
pub fn checker() -> Option<Arc<Checker>> {
    if let Some(checker) = CHECKER.get() {
        return Some(checker.clone());
    }
    if !LOADING.swap(true, Ordering::SeqCst) {
        std::thread::spawn(|| {
            let checker = Checker::new(
                &[
                    (
                        embedded!("../assets/dictionaries/en_US.aff"),
                        embedded!("../assets/dictionaries/en_US.dic"),
                    ),
                    (
                        embedded!("../assets/dictionaries/fr_FR.aff"),
                        embedded!("../assets/dictionaries/fr_FR.dic"),
                    ),
                ],
                Some(crate::cli::data_dir().join("dictionary.txt")),
            );
            let _ = CHECKER.set(Arc::new(checker));
        });
    }
    None
}

/// Whether the prose of a language can be checked.
pub fn supports(language: &str) -> bool {
    matches!(
        language,
        "rs" | "js"
            | "ts"
            | "jsx"
            | "tsx"
            | "java"
            | "c"
            | "cpp"
            | "h"
            | "cs"
            | "go"
            | "kt"
            | "swift"
            | "php"
            | "py"
            | "sh"
            | "rb"
            | "yaml"
            | "yml"
            | "toml"
            | "md"
            | "txt"
            | "rst"
            | "adoc"
    )
}

// ---- Which text is prose ---------------------------------------------------------------------

/// The ranges of `text` that are prose in a file of `language`: comments and strings, or the
/// whole text of a prose file.
pub fn prose(text: &str, language: &str) -> Vec<Range<usize>> {
    let (line_comment, block_comment, quotes): (Option<&str>, bool, &str) = match language {
        "rs" => (Some("//"), true, "\""),
        "js" | "ts" | "jsx" | "tsx" => (Some("//"), true, "\"'`"),
        "java" | "c" | "cpp" | "h" | "cs" | "go" | "kt" | "swift" | "php" => {
            (Some("//"), true, "\"'")
        }
        "py" | "sh" | "rb" | "yaml" | "yml" | "toml" => (Some("#"), false, "\"'"),
        "md" | "txt" | "rst" | "adoc" => return prose_file(text),
        _ => return Vec::new(),
    };
    let bytes = text.as_bytes();
    let mut ranges: Vec<Range<usize>> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &text[i..];
        if let Some(prefix) = line_comment
            && rest.starts_with(prefix)
        {
            let end = rest.find('\n').map_or(text.len(), |n| i + n);
            ranges.push(i + prefix.len()..end);
            i = end;
        } else if block_comment && rest.starts_with("/*") {
            let end = rest[2..].find("*/").map_or(text.len(), |n| i + 2 + n);
            ranges.push(i + 2..end);
            i = (end + 2).min(text.len());
        } else if let Some(quote) = rest.chars().next().filter(|c| quotes.contains(*c)) {
            // A rust lifetime or char is no string: the quote must close on the line.
            let mut end = None;
            let mut escaped = false;
            for (n, c) in rest[quote.len_utf8()..].char_indices() {
                if escaped {
                    escaped = false;
                } else if c == '\\' {
                    escaped = true;
                } else if c == quote {
                    end = Some(i + quote.len_utf8() + n);
                    break;
                } else if c == '\n' && quote != '`' {
                    break;
                }
            }
            match end {
                Some(end) => {
                    ranges.push(i + quote.len_utf8()..end);
                    i = end + quote.len_utf8();
                }
                None => i += quote.len_utf8(),
            }
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    ranges
}

/// A prose file: all of it, except the fenced blocks of code.
fn prose_file(text: &str) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start = 0;
    let mut fenced = false;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with("```") {
            if !fenced {
                ranges.push(start..offset);
            }
            fenced = !fenced;
            start = offset + line.len();
        }
        offset += line.len();
    }
    if !fenced {
        ranges.push(start..text.len());
    }
    ranges.retain(|r| !r.is_empty());
    ranges
}

/// The words of a stretch of prose worth checking, with their ranges.
fn words(text: &str, range: Range<usize>) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let slice = &text[range.clone()];
    let mut start: Option<usize> = None;
    let chars: Vec<(usize, char)> = slice.char_indices().collect();
    let boundary = |c: char| !(c.is_alphabetic() || c == '\'' || c == '’');
    for (n, &(at, c)) in chars.iter().enumerate() {
        match (start, boundary(c)) {
            (None, false) => start = Some(n),
            (Some(first), true) => {
                push_word(slice, &chars, first, n, range.start, &mut out);
                start = None;
            }
            _ => {}
        }
        let _ = at;
    }
    if let Some(first) = start {
        push_word(slice, &chars, first, chars.len(), range.start, &mut out);
    }
    out
}

fn push_word(
    slice: &str,
    chars: &[(usize, char)],
    first: usize,
    end: usize,
    base: usize,
    out: &mut Vec<Range<usize>>,
) {
    // Quotes around the word are not part of it.
    let (mut first, mut end) = (first, end);
    while first < end && matches!(chars[first].1, '\'' | '’') {
        first += 1;
    }
    while end > first && matches!(chars[end - 1].1, '\'' | '’') {
        end -= 1;
    }
    if end - first < MIN_LENGTH {
        return;
    }
    let word: String = chars[first..end].iter().map(|(_, c)| *c).collect();
    // Names of the code, acronyms and words of other alphabets are not for the dictionary.
    let inner_capital = word.chars().skip(1).any(char::is_uppercase);
    if inner_capital {
        return;
    }
    let before = first.checked_sub(1).map(|i| chars[i].1);
    let after = chars.get(end).map(|(_, c)| *c);
    let glued = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit() || "_/\\@#$".contains(c));
    if glued(before) || glued(after) {
        return;
    }
    // A file name or an address: `name.ext`, `.ext`.
    let dotted_after =
        after == Some('.') && chars.get(end + 1).is_some_and(|(_, c)| c.is_alphanumeric());
    if dotted_after || (before == Some('.') && first >= 2 && chars[first - 2].1.is_alphanumeric()) {
        return;
    }
    let start = chars[first].0;
    let stop = chars.get(end).map_or(slice.len(), |(at, _)| *at);
    out.push(base + start..base + stop);
}

// ---- Names of the code -----------------------------------------------------------------------

/// The names of the code are checked too, where they are declared (a setting).
static CHECK_NAMES: AtomicBool = AtomicBool::new(true);

pub fn set_check_names(on: bool) {
    CHECK_NAMES.store(on, Ordering::Relaxed);
}

pub fn checks_names() -> bool {
    CHECK_NAMES.load(Ordering::Relaxed)
}

/// The abbreviations programmers write that no dictionary has.
const ABBREVIATIONS: &[&str] = &[
    "addr", "alloc", "api", "app", "args", "argc", "argv", "arr", "async", "attr", "attrs", "auth",
    "bool", "btn", "buf", "bytes", "calc", "cfg", "char", "chars", "cli", "cmd", "cmp", "col",
    "cols", "config", "conn", "const", "css", "csv", "ctor", "ctx", "cwd", "dealloc", "decl",
    "def", "del", "dest", "dict", "dir", "dirs", "doc", "docs", "dom", "dst", "elem", "elems",
    "elif", "enum", "enums", "env", "envs", "eof", "err", "errs", "eval", "exe", "expr", "exprs",
    "ext", "fmt", "func", "funcs", "gen", "gui", "hex", "html", "http", "https", "idx", "impl",
    "impls", "info", "init", "int", "ints", "iter", "iters", "json", "jsx", "kwargs", "lang",
    "len", "lhs", "lib", "libs", "lsp", "malloc", "max", "min", "msg", "msgs", "mut", "mutex",
    "nav", "nullable", "num", "nums", "obj", "objs", "opt", "opts", "param", "params", "pkg",
    "pos", "prev", "proc", "procs", "ptr", "ptrs", "pub", "rect", "ref", "refs", "regex", "repo",
    "req", "res", "resp", "rhs", "rgb", "rgba", "sql", "src", "srcs", "stderr", "stdin", "stdout",
    "stmt", "str", "strs", "struct", "structs", "svg", "sync", "sys", "tcp", "tmp", "toml", "tsx",
    "txt", "udp", "uint", "uri", "url", "urls", "usize", "isize", "utf", "util", "utils", "uuid",
    "val", "vals", "var", "vars", "vec", "vecs", "xml", "yaml", "yml",
];

/// The words of a name: `parseHTTPResponse` gives `parse`, `HTTP` and `Response`;
/// `MAX_BUFFER_SIZE` gives `MAX`, `BUFFER` and `SIZE`; digits and `_` part words too.
pub fn split_identifier(name: &str) -> Vec<Range<usize>> {
    let chars: Vec<(usize, char)> = name.char_indices().collect();
    let mut out = Vec::new();
    let mut start: Option<usize> = None;
    for i in 0..chars.len() {
        let c = chars[i].1;
        if !c.is_alphabetic() {
            if let Some(first) = start.take() {
                out.push(chars[first].0..chars[i].0);
            }
            continue;
        }
        let Some(first) = start else {
            start = Some(i);
            continue;
        };
        let previous = chars[i - 1].1;
        let next = chars.get(i + 1).map(|(_, c)| *c);
        let camel = previous.is_lowercase() && c.is_uppercase();
        // The last capital of an acronym starts the next word: `HTTPResponse`.
        let acronym_end =
            previous.is_uppercase() && c.is_uppercase() && next.is_some_and(char::is_lowercase);
        if camel || acronym_end {
            out.push(chars[first].0..chars[i].0);
            start = Some(i);
        }
    }
    if let Some(first) = start {
        out.push(chars[first].0..name.len());
    }
    out
}

/// The keywords after which a name is declared, and the words that may stand between them
/// (`let mut name`).
fn declaration_keywords(
    language: &str,
) -> Option<(&'static [&'static str], &'static [&'static str])> {
    Some(match language {
        "rs" => (
            &[
                "fn", "let", "const", "static", "struct", "enum", "trait", "type", "mod", "union",
            ],
            &["mut", "ref"],
        ),
        "js" | "ts" | "jsx" | "tsx" => (
            &[
                "function",
                "const",
                "let",
                "var",
                "class",
                "interface",
                "type",
                "enum",
                "namespace",
            ],
            &[],
        ),
        "java" => (&["class", "interface", "enum", "record"], &[]),
        "cs" => (
            &[
                "class",
                "interface",
                "enum",
                "struct",
                "record",
                "namespace",
                "var",
            ],
            &[],
        ),
        "kt" => (
            &[
                "fun",
                "val",
                "var",
                "class",
                "interface",
                "object",
                "typealias",
            ],
            &[],
        ),
        "swift" => (
            &[
                "func",
                "let",
                "var",
                "class",
                "struct",
                "enum",
                "protocol",
                "typealias",
            ],
            &[],
        ),
        "go" => (&["func", "type", "var", "const"], &[]),
        "py" => (&["def", "class"], &[]),
        "rb" => (&["def", "class", "module"], &[]),
        "php" => (&["function", "class", "interface", "trait", "enum"], &[]),
        "sh" => (&["function"], &[]),
        "c" | "cpp" | "h" => (&["struct", "class", "enum", "union", "namespace"], &[]),
        _ => return None,
    })
}

/// The names declared in the code of `text` (after `fn`, `let`, `class`…), outside the comments
/// and the strings: the names of the libraries, only used, are not checked.
pub fn declared_names(text: &str, language: &str) -> Vec<Range<usize>> {
    let Some((keywords, between)) = declaration_keywords(language) else {
        return Vec::new();
    };
    let prose = prose(text, language);
    let name_char = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let mut tokens: Vec<Range<usize>> = Vec::new();
    let mut p = 0;
    let mut i = 0;
    while i < text.len() {
        while p < prose.len() && prose[p].end <= i {
            p += 1;
        }
        if p < prose.len() && prose[p].start <= i {
            i = prose[p].end;
            continue;
        }
        let Some(c) = text[i..].chars().next() else {
            break;
        };
        if name_char(c) {
            let end = text[i..]
                .char_indices()
                .find(|(_, c)| !name_char(*c))
                .map_or(text.len(), |(n, _)| i + n);
            tokens.push(i..end);
            i = end;
        } else {
            i += c.len_utf8();
        }
    }
    let next_to = |a: &Range<usize>, b: &Range<usize>| text[a.end..b.start].trim().is_empty();
    let mut names = Vec::new();
    for (n, token) in tokens.iter().enumerate() {
        let word = &text[token.clone()];
        if !keywords.contains(&word) {
            continue;
        }
        let mut at = n + 1;
        while at < tokens.len()
            && between.contains(&&text[tokens[at].clone()])
            && next_to(&tokens[at - 1], &tokens[at])
        {
            at += 1;
        }
        let Some(name) = tokens.get(at) else {
            continue;
        };
        let first = text[name.clone()].chars().next();
        if next_to(&tokens[at - 1], name)
            && first.is_some_and(|c| !c.is_ascii_digit())
            && !keywords.contains(&&text[name.clone()])
        {
            names.push(name.clone());
        }
    }
    names
}

/// Whether a word of a name is right: short, a known abbreviation, an acronym of a name that is
/// not all capitals, or in a dictionary.
fn name_word_right(checker: &Checker, word: &str, screaming: bool) -> bool {
    let count = word.chars().count();
    if count < MIN_LENGTH {
        return true;
    }
    let lower = word.to_lowercase();
    if ABBREVIATIONS.contains(&lower.as_str()) {
        return true;
    }
    if !screaming && word.chars().all(char::is_uppercase) {
        return true;
    }
    checker.is_correct(word) || checker.is_correct(&lower)
}

/// The misspelled words of the names declared in `text`.
pub fn name_typos(checker: &Checker, text: &str, language: &str) -> Vec<Range<usize>> {
    if text.len() > MAX_TEXT {
        return Vec::new();
    }
    let mut found = Vec::new();
    for name in declared_names(text, language) {
        let identifier = &text[name.clone()];
        let screaming = !identifier.chars().any(char::is_lowercase);
        for word in split_identifier(identifier) {
            if !name_word_right(checker, &identifier[word.clone()], screaming) {
                found.push(name.start + word.start..name.start + word.end);
                if found.len() >= MAX_TYPOS {
                    return found;
                }
            }
        }
    }
    found
}

/// The whole name around a word of it.
pub fn identifier_around(text: &str, word: Range<usize>) -> Range<usize> {
    let name_char = |c: char| c.is_alphanumeric() || c == '_' || c == '$';
    let start = text[..word.start]
        .char_indices()
        .rev()
        .take_while(|(_, c)| name_char(*c))
        .last()
        .map_or(word.start, |(i, _)| i);
    let end = text[word.end..]
        .char_indices()
        .find(|(_, c)| !name_char(*c))
        .map_or(text.len(), |(i, _)| word.end + i);
    start..end
}

/// The name with one of its words replaced by a suggestion, in the case of the word it replaces
/// (`recieveData` and `receive` give `receiveData`). None when the suggestion is not one word.
pub fn renamed(identifier: &str, word: Range<usize>, suggestion: &str) -> Option<String> {
    if suggestion.is_empty() || !suggestion.chars().all(char::is_alphabetic) {
        return None;
    }
    let original = identifier.get(word.clone())?;
    let capitals = original.chars().count() > 1 && !original.chars().any(char::is_lowercase);
    let adapted = if capitals {
        suggestion.to_uppercase()
    } else if original.chars().next().is_some_and(char::is_uppercase) {
        let mut chars = suggestion.chars();
        chars
            .next()
            .map(|c| c.to_uppercase().chain(chars).collect())
            .unwrap_or_default()
    } else {
        suggestion.to_lowercase()
    };
    Some(format!(
        "{}{adapted}{}",
        &identifier[..word.start],
        &identifier[word.end..]
    ))
}

/// The misspelled words of the prose of `text`.
pub fn typos(checker: &Checker, text: &str, language: &str) -> Vec<Range<usize>> {
    if text.len() > MAX_TEXT {
        return Vec::new();
    }
    let mut found = Vec::new();
    for range in prose(text, language) {
        for word in words(text, range) {
            if !checker.is_correct(&text[word.clone()]) {
                found.push(word);
                if found.len() >= MAX_TYPOS {
                    return found;
                }
            }
        }
    }
    found
}

#[cfg(test)]
#[path = "../test/spelling/tests.rs"]
mod tests;
