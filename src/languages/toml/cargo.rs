//! Completion of the keys of a `Cargo.toml` without the language server: its tables, the keys of
//! `[package]`, `[profile.*]` and `[lib]`, the fields of a dependency and the editions.

use crate::languages::{Completion, CompletionItem, ItemKind};

const TABLES: &[&str] = &[
    "package",
    "dependencies",
    "dev-dependencies",
    "build-dependencies",
    "features",
    "lib",
    "[bin]",
    "[example]",
    "[test]",
    "[bench]",
    "workspace",
    "workspace.package",
    "workspace.dependencies",
    "workspace.lints.rust",
    "workspace.lints.clippy",
    "lints.rust",
    "lints.clippy",
    "profile.dev",
    "profile.release",
    "profile.test",
    "profile.bench",
    "patch.crates-io",
    "target.'cfg(windows)'.dependencies",
    "target.'cfg(unix)'.dependencies",
    "badges",
];

const PACKAGE: &[&str] = &[
    "name",
    "version",
    "edition",
    "rust-version",
    "description",
    "authors",
    "license",
    "license-file",
    "repository",
    "homepage",
    "documentation",
    "readme",
    "keywords",
    "categories",
    "publish",
    "build",
    "links",
    "include",
    "exclude",
    "default-run",
    "autobins",
    "autoexamples",
    "autotests",
    "autobenches",
    "resolver",
    "workspace",
    "metadata",
];

const DEPENDENCY: &[&str] = &[
    "version",
    "path",
    "git",
    "branch",
    "tag",
    "rev",
    "features",
    "default-features",
    "optional",
    "package",
    "workspace",
    "registry",
];

const PROFILE: &[&str] = &[
    "opt-level",
    "debug",
    "debug-assertions",
    "overflow-checks",
    "lto",
    "panic",
    "incremental",
    "codegen-units",
    "rpath",
    "strip",
    "split-debuginfo",
    "inherits",
];

const TARGET: &[&str] = &[
    "name",
    "path",
    "crate-type",
    "proc-macro",
    "test",
    "doctest",
    "bench",
    "doc",
    "harness",
    "required-features",
    "edition",
];

const WORKSPACE: &[&str] = &["members", "exclude", "default-members", "resolver"];

const EDITIONS: &[&str] = &["2024", "2021", "2018", "2015"];

/// Whether a TOML text is a manifest of Cargo.
pub fn is_manifest(text: &str) -> bool {
    text.lines().any(|l| {
        let l = l.trim();
        l == "[package]" || l == "[workspace]" || l == "[dependencies]"
    })
}

/// The table of the lines before `line_start` (`package`, `profile.release`), empty before any.
fn table_at(text: &str, line_start: usize) -> String {
    text[..line_start]
        .lines()
        .rev()
        .find_map(|l| {
            let l = l.trim();
            let inner = l.strip_prefix("[[").and_then(|l| l.split_once("]]"));
            let inner = inner.or_else(|| l.strip_prefix('[').and_then(|l| l.split_once(']')));
            inner.map(|(name, _)| name.trim().to_string())
        })
        .unwrap_or_default()
}

fn is_key_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '-'
}

/// Where the word at `offset` starts: a key has dashes.
pub fn word_start(text: &str, offset: usize) -> usize {
    let mut from = offset;
    for (i, c) in text[..offset].char_indices().rev() {
        if !is_key_char(c) {
            break;
        }
        from = i;
    }
    from
}

fn items(words: &[&str], kind: ItemKind) -> Vec<CompletionItem> {
    words
        .iter()
        .enumerate()
        .map(|(i, w)| CompletionItem::new(*w, kind).rank(i as u32))
        .collect()
}

/// The keys, tables or values the position of `offset` takes.
pub fn complete(text: &str, offset: usize, explicit: bool) -> Option<Completion> {
    let offset = offset.min(text.len());
    if !is_manifest(text) {
        return None;
    }
    let from = word_start(text, offset);
    if from == offset && !explicit {
        return None;
    }
    let line_start = text[..from].rfind('\n').map_or(0, |i| i + 1);
    let before = text[line_start..from].trim_start();
    // A table: `[pro`, `[[bi`.
    if before == "[" || before == "[[" {
        let double = before == "[[";
        let words: Vec<&str> = TABLES
            .iter()
            .filter(|t| t.starts_with('[') == double)
            .map(|t| t.trim_matches(['[', ']']))
            .collect();
        return Some(Completion {
            from,
            items: items(&words, ItemKind::Module),
        });
    }
    let table = table_at(text, line_start);
    // A value: `edition = "20`.
    if let Some(key) = before
        .strip_suffix('"')
        .and_then(|b| b.trim_end().strip_suffix('='))
        .map(str::trim)
        && key == "edition"
    {
        return Some(Completion {
            from,
            items: items(EDITIONS, ItemKind::Constant),
        });
    }
    // A field of a dependency: `serde = { ver`.
    let dependencies = table.ends_with("dependencies");
    if dependencies && before.contains('{') && before.matches('"').count().is_multiple_of(2) {
        return Some(Completion {
            from,
            items: items(DEPENDENCY, ItemKind::Property),
        });
    }
    if !before.is_empty() {
        return None;
    }
    let keys = match table.as_str() {
        "package" | "workspace.package" => PACKAGE,
        "workspace" => WORKSPACE,
        "lib" | "bin" | "example" | "test" | "bench" => TARGET,
        t if t.starts_with("profile.") => PROFILE,
        t if t.starts_with("dependencies.") || t.contains("dependencies.") => DEPENDENCY,
        _ => return None,
    };
    Some(Completion {
        from,
        items: items(keys, ItemKind::Property),
    })
}
