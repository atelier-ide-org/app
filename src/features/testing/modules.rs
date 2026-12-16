//! The modules of a Cargo package, with the file of each: `cargo test` names a test by its
//! module (`editor::tests::moves`), and only the `mod` declarations, with their `#[path]`, tell
//! which file that is.

use crate::plugins::builtins::cargo::Package;
use std::{
    collections::HashSet,
    path::{Component, Path, PathBuf},
};
use tree_sitter::Node;

/// A file that is a module of a target of a package.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Module {
    /// The arguments of cargo that name its target: `--lib`, `--bin app`.
    pub target: Vec<String>,
    /// The name of its target as the test programs have it (`atelier_ide`).
    pub crate_name: String,
    /// The root file of its target, as cargo prints it (`src/main.rs`).
    pub root: PathBuf,
    /// Empty for the root file.
    pub path: Vec<String>,
    pub file: PathBuf,
}

/// The path without its `.` and `..`, which `#[path = "../…"]` brings.
pub fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The modules of every target of a package that can have tests.
pub fn of_package(package: &Package) -> Vec<Module> {
    let mut roots: Vec<(Vec<String>, String, PathBuf)> = Vec::new();
    if let Some((name, path)) = library(package) {
        roots.push((vec!["--lib".into()], name, path));
    }
    for target in &package.targets {
        if let Some(path) = &target.path {
            roots.push((
                vec![format!("--{}", target.kind.name()), target.name.clone()],
                target.name.clone(),
                path.clone(),
            ));
        }
    }
    let mut out = Vec::new();
    for (target, name, root) in roots {
        let mut walk = Walk {
            target,
            crate_name: name.replace('-', "_"),
            root: root.clone(),
            seen: HashSet::new(),
            out: &mut out,
        };
        walk.file(&normalize(&root), Vec::new(), true);
    }
    out
}

/// The library of a package: the one its `[lib]` table names, or `src/lib.rs`.
fn library(package: &Package) -> Option<(String, PathBuf)> {
    let text = std::fs::read_to_string(package.dir.join("Cargo.toml")).ok()?;
    let doc = text.parse::<toml_edit::DocumentMut>().ok()?;
    let table = doc.get("lib");
    let get = |key: &str| {
        table
            .and_then(|t| t.get(key))
            .and_then(|v| v.as_str())
            .map(str::to_string)
    };
    let path = package
        .dir
        .join(get("path").unwrap_or_else(|| "src/lib.rs".into()));
    path.is_file()
        .then(|| (get("name").unwrap_or_else(|| package.name.clone()), path))
}

struct Walk<'a> {
    target: Vec<String>,
    crate_name: String,
    root: PathBuf,
    seen: HashSet<PathBuf>,
    out: &'a mut Vec<Module>,
}

impl Walk<'_> {
    /// Reads a module file. `owner`: its modules are next to it (`main.rs`, `mod.rs`), not in
    /// a folder of its name.
    fn file(&mut self, file: &Path, path: Vec<String>, owner: bool) {
        if !self.seen.insert(file.to_path_buf()) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(file) else {
            return;
        };
        self.out.push(Module {
            target: self.target.clone(),
            crate_name: self.crate_name.clone(),
            root: self.root.clone(),
            path: path.clone(),
            file: file.to_path_buf(),
        });
        // Most files declare no module: they are not parsed.
        if !text.contains("mod ") {
            return;
        }
        let Some(tree) = crate::languages::rust::analysis::parse(&text) else {
            return;
        };
        let here = file.parent().unwrap_or(Path::new("")).to_path_buf();
        let below = if owner {
            here.clone()
        } else {
            here.join(file.file_stem().unwrap_or_default())
        };
        let mut found = Vec::new();
        declared(tree.root_node(), &text, &here, &below, &path, &mut found);
        for (file, path, owner) in found {
            self.file(&file, path, owner);
        }
    }
}

/// The modules an item list declares in files of their own. `here` is the folder `#[path]`
/// starts from, `below` the one of the modules without it.
fn declared(
    parent: Node,
    text: &str,
    here: &Path,
    below: &Path,
    path: &[String],
    out: &mut Vec<(PathBuf, Vec<String>, bool)>,
) {
    let mut given: Option<String> = None;
    for node in parent.named_children(&mut parent.walk()) {
        match node.kind() {
            "attribute_item" => {
                let attribute = &text[node.byte_range()];
                let inner = attribute.trim_start_matches("#[").trim_start();
                if let Some(value) = inner
                    .strip_prefix("path")
                    .and_then(|r| r.trim_start().strip_prefix('='))
                {
                    given = value.split('"').nth(1).map(str::to_string);
                }
                continue;
            }
            "line_comment" | "block_comment" => continue,
            "mod_item" => {
                let Some(name) = node.child_by_field_name("name") else {
                    continue;
                };
                let name = text[name.byte_range()].trim_start_matches("r#").to_string();
                let mut path = path.to_vec();
                path.push(name.clone());
                if let Some(body) = node.child_by_field_name("body") {
                    let folder = below.join(given.as_deref().unwrap_or(&name));
                    declared(body, text, &folder, &folder, &path, out);
                } else if let Some(given) = &given {
                    // A file named by `#[path]` keeps its modules next to it, as `mod.rs` does.
                    out.push((normalize(&here.join(given)), path, true));
                } else {
                    let file = below.join(format!("{name}.rs"));
                    if file.is_file() {
                        out.push((normalize(&file), path, false));
                    } else {
                        out.push((normalize(&below.join(&name).join("mod.rs")), path, true));
                    }
                }
            }
            _ => {}
        }
        given = None;
    }
}

#[cfg(test)]
#[path = "../../../test/features/testing/modules_tests.rs"]
mod tests;
