//! Project Structure (Ctrl+Alt+Shift+S), as IntelliJ's Modules page shows it: the modules of the
//! project (the Maven modules of the `pom.xml` tree, the Gradle projects of `settings.gradle`,
//! the members of a Cargo workspace, the packages of an npm or pnpm workspace), each with its SDK
//! and language level when the build says them, its source and test folders and its libraries.
//! What maps to the build file can be changed here: the language level and the SDK, the
//! dependencies, the source and test folders. Each change is a small edit of the build file,
//! shown before it is made, then made in the editor, where it can be undone. The libraries of
//! a Gradle version catalog (`libs.…`) are shown as what they resolve to.

pub mod edit;

use super::Ide;
use crate::plugins::builtins::{cargo, gradle, maven, node};
use crate::ui;
use eframe::egui::{self, FontId, RichText, vec2};
use regex::Regex;
use serde_json::Value;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::LazyLock,
    thread::{self, JoinHandle},
};

/// Folders a workspace pattern never goes into.
const SKIPPED: [&str; 5] = ["node_modules", "target", "build", "dist", "out"];
/// How deep `**` looks.
const MAX_DEPTH: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Maven,
    Gradle,
    Cargo,
    Node,
}

impl System {
    fn icon(self) -> &'static str {
        match self {
            System::Maven => "maven/icon",
            System::Gradle => "gradle/icon",
            System::Cargo => "cargo/icon",
            System::Node => "node/icon",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            System::Maven => "Maven",
            System::Gradle => "Gradle",
            System::Cargo => "Cargo",
            System::Node => "Node.js",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderKind {
    Sources,
    Resources,
    Tests,
    TestResources,
}

impl FolderKind {
    fn label(self) -> &'static str {
        match self {
            FolderKind::Sources => tr!("structure.sources"),
            FolderKind::Resources => tr!("structure.resources"),
            FolderKind::Tests => tr!("structure.tests"),
            FolderKind::TestResources => tr!("structure.test_resources"),
        }
    }
}

/// A library a module declares.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub name: String,
    pub version: String,
    /// `compile`, `test`, `implementation`, `dev`…: the build's own word.
    pub scope: String,
    /// What the build file writes when it is not the name: the reference to the version
    /// catalog (`libs.guava`, `libs.bundles.groovy`).
    pub declared: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Module {
    pub system: System,
    pub name: String,
    pub dir: PathBuf,
    pub build_file: PathBuf,
    /// The SDK the build asks for: a Java toolchain, a Rust toolchain, the engines of Node.js.
    pub sdk: Option<String>,
    /// The language level: the Java release, the edition of Rust, the target of TypeScript.
    pub level: Option<String>,
    /// The folders of the module that are there, from its folder.
    pub folders: Vec<(FolderKind, String)>,
    pub libraries: Vec<Library>,
}

impl Module {
    /// Its folder from the root of the project, `.` for the root.
    pub fn rel(&self, root: &Path) -> String {
        match self.dir.strip_prefix(root) {
            Ok(rel) if rel.as_os_str().is_empty() => ".".into(),
            Ok(rel) => rel.to_string_lossy().replace('\\', "/"),
            Err(_) => self.dir.to_string_lossy().into_owned(),
        }
    }
}

/// The folders of a module among the usual ones, those that are there.
fn folders(dir: &Path, candidates: &[(FolderKind, &str)]) -> Vec<(FolderKind, String)> {
    candidates
        .iter()
        .filter(|(_, rel)| dir.join(rel).is_dir())
        .map(|(kind, rel)| (*kind, rel.to_string()))
        .collect()
}

const JVM_FOLDERS: [(FolderKind, &str); 10] = [
    (FolderKind::Sources, "src/main/java"),
    (FolderKind::Sources, "src/main/kotlin"),
    (FolderKind::Sources, "src/main/groovy"),
    (FolderKind::Sources, "src/main/scala"),
    (FolderKind::Resources, "src/main/resources"),
    (FolderKind::Tests, "src/test/java"),
    (FolderKind::Tests, "src/test/kotlin"),
    (FolderKind::Tests, "src/test/groovy"),
    (FolderKind::Tests, "src/test/scala"),
    (FolderKind::TestResources, "src/test/resources"),
];

// ---- Maven ---------------------------------------------------------------------------------

static POM_PROPERTY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"<(maven\.compiler\.release|maven\.compiler\.source|java\.version)>\s*([^<\s]+)\s*</",
    )
    .expect("regex")
});
static COMPILER_SETTING: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"<(release|source)>\s*([^<\s]+)\s*</").expect("regex"));
static SOURCE_DIRECTORY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"<(sourceDirectory|testSourceDirectory)>\s*([^<]+?)\s*</").expect("regex")
});

/// A value of the pom, with a `${property}` the pom defines replaced.
fn pom_value(text: &str, value: &str) -> Option<String> {
    let Some(name) = value.strip_prefix("${").and_then(|v| v.strip_suffix('}')) else {
        return Some(value.to_string());
    };
    let pattern = format!(r"<{}>\s*([^<\s]+)\s*</", regex::escape(name));
    let found = Regex::new(&pattern).ok()?.captures(text)?[1].to_string();
    (!found.starts_with("${")).then_some(found)
}

/// The Java release of a pom: the compiler plugin's `release` or `source`, else the properties
/// `maven.compiler.release`, `maven.compiler.source` or `java.version` (Spring Boot).
pub fn pom_java_level(text: &str) -> Option<String> {
    if let Some(start) = text.find("<artifactId>maven-compiler-plugin</artifactId>") {
        let plugin = &text[start..];
        let plugin = &plugin[..plugin.find("</plugin>").unwrap_or(plugin.len())];
        let mut settings: Vec<(String, String)> = COMPILER_SETTING
            .captures_iter(plugin)
            .map(|c| (c[1].to_string(), c[2].to_string()))
            .collect();
        settings.sort_by_key(|(name, _)| name != "release");
        if let Some(level) = settings.iter().find_map(|(_, v)| pom_value(text, v)) {
            return Some(level);
        }
    }
    let mut properties: Vec<(String, String)> = POM_PROPERTY
        .captures_iter(text)
        .map(|c| (c[1].to_string(), c[2].to_string()))
        .collect();
    let rank = |name: &str| match name {
        "maven.compiler.release" => 0,
        "maven.compiler.source" => 1,
        _ => 2,
    };
    properties.sort_by_key(|(name, _)| rank(name));
    properties.iter().find_map(|(_, v)| pom_value(text, v))
}

fn maven_module(dir: &Path, text: &str, project: &maven::Project, level: Option<String>) -> Module {
    let mut found = folders(dir, &JVM_FOLDERS);
    for caps in SOURCE_DIRECTORY.captures_iter(text) {
        let kind = if &caps[1] == "sourceDirectory" {
            FolderKind::Sources
        } else {
            FolderKind::Tests
        };
        let rel = caps[2]
            .trim_start_matches("${project.basedir}/")
            .to_string();
        if !rel.contains("${") && !found.iter().any(|(_, r)| *r == rel) {
            found.push((kind, rel));
        }
    }
    Module {
        system: System::Maven,
        name: if project.name.is_empty() {
            project.artifact.clone()
        } else {
            project.name.clone()
        },
        dir: dir.to_path_buf(),
        build_file: dir.join("pom.xml"),
        sdk: None,
        level,
        folders: found,
        libraries: project
            .dependencies
            .iter()
            .map(|d| Library {
                name: format!("{}:{}", d.group, d.artifact),
                version: d.version.clone(),
                scope: d.scope.clone(),
                ..Default::default()
            })
            .collect(),
    }
}

/// The Maven modules: the `pom.xml` of the root and the modules it lists, down the tree; without
/// one, every `pom.xml` of the project, as the Maven tool window lists them.
pub fn maven_modules(root: &Path) -> Vec<Module> {
    fn walk(
        dir: &Path,
        inherited: Option<String>,
        depth: usize,
        seen: &mut HashSet<PathBuf>,
        out: &mut Vec<Module>,
    ) {
        if depth == 0 || !seen.insert(dir.to_path_buf()) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(dir.join("pom.xml")) else {
            return;
        };
        let Some(project) = maven::read_pom(&text) else {
            return;
        };
        let level = pom_java_level(&text).or(inherited);
        out.push(maven_module(dir, &text, &project, level.clone()));
        for module in &project.modules {
            let path = dir.join(module);
            let sub = if module.ends_with(".xml") {
                path.parent().map(Path::to_path_buf).unwrap_or(path)
            } else {
                path
            };
            walk(&sub, level.clone(), depth - 1, seen, out);
        }
    }
    let mut out = Vec::new();
    if root.join("pom.xml").is_file() {
        walk(root, None, 8, &mut HashSet::new(), &mut out);
        return out;
    }
    for project in maven::scan(root) {
        if let Ok(text) = std::fs::read_to_string(project.dir.join("pom.xml")) {
            out.push(maven_module(
                &project.dir,
                &text,
                &project,
                pom_java_level(&text),
            ));
        }
    }
    out
}

// ---- Gradle --------------------------------------------------------------------------------

static TOOLCHAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:JavaLanguageVersion\.of\(\s*|jvmToolchain\(\s*)(\d+)").expect("regex")
});
static COMPATIBILITY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?:sourceCompatibility|release)\s*(?:=|\.set\()\s*(?:JavaVersion\.VERSION_|JavaVersion\.toVersion\()?["']?([\d._]+)"#,
    )
    .expect("regex")
});
static GRADLE_DEPENDENCY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?m)(?:^|[{;\s])\s*(implementation|api|compileOnly|runtimeOnly|testImplementation|testCompileOnly|testRuntimeOnly|annotationProcessor|kapt|ksp|developmentOnly|compile|testCompile)\s*\(?\s*(?:(?:enforcedPlatform|platform)\(\s*)?(?:["']([^"']+)["']|project\(\s*(?:path\s*[:=]\s*)?["']([^"']+)["']|(libs\.[\w.]+))"#,
    )
    .expect("regex")
});

/// The Java of a build file: the toolchain (the SDK), and the release it compiles for.
pub fn gradle_java(text: &str) -> (Option<String>, Option<String>) {
    let toolchain = TOOLCHAIN.captures(text).map(|c| c[1].to_string());
    let level = COMPATIBILITY
        .captures(text)
        .map(|c| c[1].replace('_', "."))
        .or_else(|| toolchain.clone());
    (toolchain.map(|v| format!("Java {v}")), level)
}

/// The dependencies a build file declares, in its order.
pub fn gradle_libraries(text: &str) -> Vec<Library> {
    GRADLE_DEPENDENCY
        .captures_iter(text)
        .map(|caps| {
            let scope = caps[1].to_string();
            if let Some(coordinates) = caps.get(2) {
                let mut parts = coordinates.as_str().splitn(3, ':');
                let (group, artifact, version) = (parts.next(), parts.next(), parts.next());
                match (group, artifact) {
                    (Some(group), Some(artifact)) => Library {
                        name: format!("{group}:{artifact}"),
                        version: version.unwrap_or("").to_string(),
                        scope,
                        ..Default::default()
                    },
                    _ => Library {
                        name: coordinates.as_str().to_string(),
                        version: String::new(),
                        scope,
                        ..Default::default()
                    },
                }
            } else {
                let name = caps
                    .get(3)
                    .map(|p| format!("project {}", p.as_str()))
                    .or_else(|| caps.get(4).map(|l| l.as_str().to_string()))
                    .unwrap_or_default();
                Library {
                    name,
                    version: String::new(),
                    scope,
                    ..Default::default()
                }
            }
        })
        .collect()
}

/// The libraries of a build file with their references to the version catalog resolved:
/// `libs.guava` is the library it names, `libs.bundles.x` the libraries of the bundle. A
/// reference the catalog does not know stays as it is.
pub fn resolve_catalog(
    libraries: Vec<Library>,
    catalog: Option<&gradle::catalog::Catalog>,
) -> Vec<Library> {
    use gradle::catalog::Resolved;
    let Some(catalog) = catalog else {
        return libraries;
    };
    let mut out = Vec::new();
    for library in libraries {
        let entries = match catalog.resolve(&library.name) {
            Some(Resolved::Library(entry)) => vec![entry],
            Some(Resolved::Bundle(entries)) => entries,
            _ => {
                out.push(library);
                continue;
            }
        };
        for entry in entries {
            out.push(Library {
                name: entry.module.clone(),
                version: entry.version.clone(),
                scope: library.scope.clone(),
                declared: library.name.clone(),
            });
        }
    }
    out
}

/// A build file with its `libs.versions.x` (`.get()`, `.toInt()`) replaced by the versions of
/// the catalog, so that `JavaLanguageVersion.of(libs.versions.java.get().toInt())` says its Java.
pub fn with_catalog_versions(text: &str, catalog: Option<&gradle::catalog::Catalog>) -> String {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"libs\.versions\.([\w.]+)(?:\(\))?(?:\.toInt\(\)|\.toString\(\))?")
            .expect("regex")
    });
    let Some(catalog) = catalog else {
        return text.to_string();
    };
    VERSION
        .replace_all(text, |caps: &regex::Captures| {
            let name = caps[1].trim_end_matches('.');
            catalog
                .version(name.strip_suffix(".get").unwrap_or(name))
                .map_or_else(|| caps[0].to_string(), str::to_string)
        })
        .into_owned()
}

/// The Gradle projects of `settings.gradle(.kts)`. A subproject that says nothing of its Java
/// takes the one of the root build (`allprojects`, `subprojects`).
pub fn gradle_modules(root: &Path) -> Vec<Module> {
    let mut inherited = (None, None);
    let catalog = gradle::catalog::Catalog::load(root);
    gradle::scan(root)
        .into_iter()
        .map(|project| {
            let file = gradle::build_file(&project.dir);
            let text = file
                .as_ref()
                .and_then(|f| std::fs::read_to_string(f).ok())
                .unwrap_or_default();
            let (sdk, level) = gradle_java(&with_catalog_versions(&text, catalog.as_ref()));
            if project.path == ":" {
                inherited = (sdk.clone(), level.clone());
            }
            Module {
                system: System::Gradle,
                name: project.name.clone(),
                build_file: file.unwrap_or_else(|| project.dir.join("build.gradle.kts")),
                sdk: sdk.or_else(|| inherited.0.clone()),
                level: level.or_else(|| inherited.1.clone()),
                folders: folders(&project.dir, &JVM_FOLDERS),
                libraries: resolve_catalog(gradle_libraries(&text), catalog.as_ref()),
                dir: project.dir,
            }
        })
        .collect()
}

// ---- Workspaces ----------------------------------------------------------------------------

/// A name against a pattern where `*` stands for any text.
fn wildcard(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, tail)) => name.strip_prefix(head).is_some_and(|rest| {
            rest.char_indices()
                .map(|(i, _)| i)
                .chain([rest.len()])
                .any(|i| wildcard(tail, &rest[i..]))
        }),
    }
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
            !name.starts_with('.') && !SKIPPED.contains(&name)
        })
        .collect();
    out.sort();
    out
}

/// The folders the patterns of a workspace name (`packages/*`, `apps/**`, `crates/core`), without
/// those a `!pattern` or `exclude` takes off.
pub fn expand(root: &Path, patterns: &[String], excluded: &[String]) -> Vec<PathBuf> {
    fn walk(dir: &Path, segments: &[&str], depth: usize, out: &mut Vec<PathBuf>) {
        let Some((first, rest)) = segments.split_first() else {
            if !out.contains(&dir.to_path_buf()) {
                out.push(dir.to_path_buf());
            }
            return;
        };
        match *first {
            "**" => {
                walk(dir, rest, depth, out);
                if depth > 0 {
                    for sub in subfolders(dir) {
                        walk(&sub, segments, depth - 1, out);
                    }
                }
            }
            "" | "." => walk(dir, rest, depth, out),
            pattern if pattern.contains('*') => {
                for sub in subfolders(dir) {
                    let name = sub.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    if wildcard(pattern, name) {
                        walk(&sub, rest, depth, out);
                    }
                }
            }
            name => {
                let sub = dir.join(name);
                if sub.is_dir() {
                    walk(&sub, rest, depth, out);
                }
            }
        }
    }
    let run = |patterns: Vec<&str>| {
        let mut out = Vec::new();
        for pattern in patterns {
            let segments: Vec<&str> = pattern.trim_end_matches('/').split('/').collect();
            walk(root, &segments, MAX_DEPTH, &mut out);
        }
        out
    };
    let mut gone = run(excluded.iter().map(String::as_str).collect());
    gone.extend(run(patterns
        .iter()
        .filter_map(|p| p.strip_prefix('!'))
        .collect()));
    let mut out = run(patterns
        .iter()
        .map(String::as_str)
        .filter(|p| !p.starts_with('!'))
        .collect());
    out.retain(|dir| !gone.contains(dir));
    out
}

// ---- Cargo ---------------------------------------------------------------------------------

/// A key of `[package]`, or the one of `[workspace.package]` when it says `workspace = true`.
fn package_key(
    doc: &toml_edit::DocumentMut,
    workspace: Option<&toml_edit::DocumentMut>,
    key: &str,
) -> Option<String> {
    let item = doc.get("package")?.get(key)?;
    if let Some(value) = item.as_str() {
        return Some(value.to_string());
    }
    let inherits = item
        .get("workspace")
        .and_then(|w| w.as_bool())
        .unwrap_or(false);
    if !inherits {
        return None;
    }
    workspace?
        .get("workspace")?
        .get("package")?
        .get(key)?
        .as_str()
        .map(str::to_string)
}

/// The version of a dependency of `Cargo.toml`: its version, its path, its git, or the one of
/// the workspace.
fn cargo_version(
    name: &str,
    item: &toml_edit::Item,
    workspace: Option<&toml_edit::DocumentMut>,
) -> String {
    if let Some(version) = item.as_str() {
        return version.to_string();
    }
    let get = |key: &str| item.get(key).and_then(|v| v.as_str()).map(str::to_string);
    if item
        .get("workspace")
        .and_then(|w| w.as_bool())
        .unwrap_or(false)
    {
        return workspace
            .and_then(|w| w.get("workspace"))
            .and_then(|w| w.get("dependencies"))
            .and_then(|d| d.get(name))
            .map(|d| cargo_version(name, d, None))
            .unwrap_or_default();
    }
    get("version")
        .or_else(|| get("path").map(|p| format!("path: {p}")))
        .or_else(|| get("git").map(|g| format!("git: {g}")))
        .unwrap_or_default()
}

/// The dependencies of a `Cargo.toml`: `[dependencies]`, `[dev-dependencies]`,
/// `[build-dependencies]`, and those of a `[target.….dependencies]` table.
pub fn cargo_libraries(
    doc: &toml_edit::DocumentMut,
    workspace: Option<&toml_edit::DocumentMut>,
) -> Vec<Library> {
    let mut out = Vec::new();
    let mut add = |table: Option<&toml_edit::Item>, scope: &str| {
        let Some(table) = table.and_then(|t| t.as_table_like()) else {
            return;
        };
        for (name, item) in table.iter() {
            out.push(Library {
                name: name.to_string(),
                version: cargo_version(name, item, workspace),
                scope: scope.to_string(),
                ..Default::default()
            });
        }
    };
    let tables = [
        ("dependencies", "normal"),
        ("dev-dependencies", "dev"),
        ("build-dependencies", "build"),
    ];
    for (key, scope) in tables {
        add(doc.get(key), scope);
    }
    if let Some(targets) = doc.get("target").and_then(|t| t.as_table_like()) {
        for (_, target) in targets.iter() {
            for (key, scope) in tables {
                add(target.get(key), scope);
            }
        }
    }
    out
}

/// The channel of the Rust toolchain a folder or one above it, in the project, fixes.
fn rust_toolchain(dir: &Path, root: &Path) -> Option<String> {
    for folder in dir.ancestors() {
        if let Ok(text) = std::fs::read_to_string(folder.join("rust-toolchain.toml")) {
            return text
                .parse::<toml_edit::DocumentMut>()
                .ok()?
                .get("toolchain")?
                .get("channel")?
                .as_str()
                .map(str::to_string);
        }
        if let Ok(text) = std::fs::read_to_string(folder.join("rust-toolchain")) {
            return text
                .lines()
                .next()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(str::to_string);
        }
        if folder == root || !folder.starts_with(root) {
            break;
        }
    }
    None
}

fn cargo_module(
    dir: &Path,
    root: &Path,
    workspace: Option<&toml_edit::DocumentMut>,
) -> Option<Module> {
    let text = std::fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    let doc = text.parse::<toml_edit::DocumentMut>().ok()?;
    let name = doc.get("package")?.get("name")?.as_str()?.to_string();
    let toolchain = rust_toolchain(dir, root);
    let rust_version = package_key(&doc, workspace, "rust-version");
    let sdk = match (toolchain, rust_version) {
        (Some(channel), _) => Some(format!("Rust {channel}")),
        (None, Some(version)) => Some(format!("Rust {version}+")),
        (None, None) => None,
    };
    Some(Module {
        system: System::Cargo,
        name,
        dir: dir.to_path_buf(),
        build_file: dir.join("Cargo.toml"),
        sdk,
        // Cargo's own default, when the package names none.
        level: Some(package_key(&doc, workspace, "edition").unwrap_or_else(|| "2015".into())),
        folders: folders(
            dir,
            &[
                (FolderKind::Sources, "src"),
                (FolderKind::Sources, "examples"),
                (FolderKind::Tests, "tests"),
                (FolderKind::Tests, "benches"),
            ],
        ),
        libraries: cargo_libraries(&doc, workspace),
    })
}

/// The packages of a Cargo workspace: the root one, then the members of `[workspace]`; without
/// a workspace, every package of the project, as the Cargo tool window lists them.
pub fn cargo_modules(root: &Path) -> Vec<Module> {
    let doc = std::fs::read_to_string(root.join("Cargo.toml"))
        .ok()
        .and_then(|t| t.parse::<toml_edit::DocumentMut>().ok());
    let strings = |key: &str| -> Vec<String> {
        doc.as_ref()
            .and_then(|d| d.get("workspace"))
            .and_then(|w| w.get(key))
            .and_then(|m| m.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str())
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default()
    };
    let members = strings("members");
    if doc.as_ref().is_some_and(|d| d.contains_key("workspace")) {
        let mut dirs = vec![root.to_path_buf()];
        for dir in expand(root, &members, &strings("exclude")) {
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
        return dirs
            .iter()
            .filter_map(|dir| cargo_module(dir, root, doc.as_ref()))
            .collect();
    }
    cargo::scan(root)
        .iter()
        .filter_map(|package| cargo_module(&package.dir, root, None))
        .collect()
}

// ---- Node.js -------------------------------------------------------------------------------

static TS_TARGET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#""target"\s*:\s*"([^"]+)""#).expect("regex"));

/// The patterns of an npm, Yarn or Bun workspace (`workspaces`), or of pnpm
/// (`pnpm-workspace.yaml`).
pub fn workspace_patterns(root: &Path) -> Vec<String> {
    let package: Option<Value> = std::fs::read_to_string(root.join("package.json"))
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let mut out: Vec<String> = Vec::new();
    if let Some(package) = &package {
        let list = package["workspaces"]
            .as_array()
            .or_else(|| package["workspaces"]["packages"].as_array());
        out.extend(
            list.into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .map(str::to_string),
        );
    }
    if let Ok(text) = std::fs::read_to_string(root.join("pnpm-workspace.yaml"))
        && let Ok(docs) = yaml_rust2::YamlLoader::load_from_str(&text)
        && let Some(list) = docs.first().and_then(|d| d["packages"].as_vec())
    {
        out.extend(list.iter().filter_map(|v| v.as_str()).map(str::to_string));
    }
    out
}

/// The version of Node.js a folder asks for: `engines.node`, else `.nvmrc` or `.node-version`
/// there or above it in the project.
fn node_version(dir: &Path, root: &Path, package: &Value) -> Option<String> {
    if let Some(engines) = package["engines"]["node"].as_str() {
        return Some(engines.to_string());
    }
    for folder in dir.ancestors() {
        for file in [".nvmrc", ".node-version"] {
            if let Ok(text) = std::fs::read_to_string(folder.join(file))
                && let Some(line) = text.lines().next().map(str::trim)
                && !line.is_empty()
            {
                return Some(line.to_string());
            }
        }
        if folder == root || !folder.starts_with(root) {
            break;
        }
    }
    None
}

pub fn node_module(dir: &Path, root: &Path) -> Option<Module> {
    let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
    let package: Value = serde_json::from_str(&text).ok()?;
    let mut libraries = Vec::new();
    for (key, scope) in [
        ("dependencies", "prod"),
        ("devDependencies", "dev"),
        ("peerDependencies", "peer"),
        ("optionalDependencies", "optional"),
    ] {
        if let Some(map) = package[key].as_object() {
            for (name, version) in map {
                libraries.push(Library {
                    name: name.clone(),
                    version: version.as_str().unwrap_or("").to_string(),
                    scope: scope.to_string(),
                    ..Default::default()
                });
            }
        }
    }
    let level = std::fs::read_to_string(dir.join("tsconfig.json"))
        .ok()
        .and_then(|t| TS_TARGET.captures(&t).map(|c| c[1].to_string()))
        .map(|target| format!("TypeScript {target}"));
    Some(Module {
        system: System::Node,
        name: package["name"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| {
                dir.file_name()
                    .map_or_else(|| "package".into(), |n| n.to_string_lossy().into_owned())
            }),
        dir: dir.to_path_buf(),
        build_file: dir.join("package.json"),
        sdk: node_version(dir, root, &package).map(|v| format!("Node.js {v}")),
        level,
        folders: folders(
            dir,
            &[
                (FolderKind::Sources, "src"),
                (FolderKind::Sources, "lib"),
                (FolderKind::Tests, "test"),
                (FolderKind::Tests, "tests"),
                (FolderKind::Tests, "__tests__"),
                (FolderKind::Tests, "spec"),
            ],
        ),
        libraries,
    })
}

/// The packages of an npm or pnpm workspace, the root one first; without a workspace, every
/// `package.json` of the project, as the npm tool window lists them.
pub fn node_modules(root: &Path) -> Vec<Module> {
    let patterns = workspace_patterns(root);
    if patterns.is_empty() {
        return node::scan(root)
            .iter()
            .filter_map(|package| node_module(&package.dir, root))
            .collect();
    }
    let mut dirs = vec![root.to_path_buf()];
    for dir in expand(root, &patterns, &[]) {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs.iter()
        .filter_map(|dir| node_module(dir, root))
        .collect()
}

/// The modules of a project, of every build it has.
pub fn modules(root: &Path) -> Vec<Module> {
    let mut out = maven_modules(root);
    out.extend(gradle_modules(root));
    out.extend(cargo_modules(root));
    out.extend(node_modules(root));
    out
}

// ---- The dialog ----------------------------------------------------------------------------

/// The fields of the page of a module, as the user types them.
#[derive(Default)]
struct Drafts {
    /// The module they are for.
    module: Option<usize>,
    level: String,
    sdk: String,
    folder: String,
    folder_test: bool,
    notation: String,
    version: String,
    scope: String,
}

impl Drafts {
    fn of(index: usize, module: &Module) -> Self {
        Self {
            module: Some(index),
            level: module.level.clone().unwrap_or_default(),
            sdk: edit::sdk_draft(module),
            scope: edit::scopes(module.system)[0].to_string(),
            ..Self::default()
        }
    }
}

/// A change to a build file, shown before it is made; or the command that makes it.
struct Pending {
    file: PathBuf,
    lines: Vec<(char, String)>,
    after: String,
    command: Option<String>,
}

type Loaded = (Vec<Module>, Option<gradle::catalog::Catalog>);

#[derive(Default)]
pub(super) struct Dialog {
    loading: Option<JoinHandle<Loaded>>,
    modules: Vec<Module>,
    /// The version catalog of the Gradle build.
    catalog: Option<gradle::catalog::Catalog>,
    selected: usize,
    /// The filter of the libraries.
    filter: String,
    drafts: Drafts,
    pending: Option<Pending>,
    /// Why the last change was not made.
    error: Option<&'static str>,
}

const LIST_WIDTH: f32 = 250.0;
const HEIGHT: f32 = 460.0;

fn load(root: PathBuf) -> JoinHandle<Loaded> {
    thread::spawn(move || {
        let catalog = gradle::catalog::Catalog::load(&root).filter(|c| !c.is_empty());
        (modules(&root), catalog)
    })
}

impl Ide {
    pub(super) fn open_project_structure(&mut self) {
        self.project_structure = Some(Dialog {
            loading: Some(load(self.root.clone())),
            ..Dialog::default()
        });
    }

    pub(super) fn project_structure_dialog(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.project_structure.as_mut() else {
            return;
        };
        if let Some(handle) = dialog.loading.take_if(|h| h.is_finished()) {
            (dialog.modules, dialog.catalog) = handle.join().unwrap_or_default();
            dialog.selected = dialog.selected.min(dialog.modules.len().saturating_sub(1));
            dialog.drafts.module = None;
        } else if dialog.loading.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let root = self.root.clone();
        let mut open: Option<PathBuf> = None;
        let mut ask: Option<edit::Ask> = None;
        let mut apply = false;
        let modal = crate::ui::modal(ctx, "project_structure").show(ctx, |ui| {
            ui.set_width(LIST_WIDTH + 600.0);
            ui::dialog_title(ui, tr!("project_structure"));
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(LIST_WIDTH);
                    ui.set_height(HEIGHT);
                    ui::section(ui, tr!("structure.modules"));
                    module_list(ui, dialog, &root);
                });
                ui.separator();
                ui.vertical(|ui| {
                    ui.set_height(HEIGHT);
                    if let Some(pending) = &dialog.pending {
                        let (ok, cancel) = preview(ui, pending, &root);
                        apply = ok;
                        if cancel {
                            dialog.pending = None;
                        }
                    } else if let Some(module) = dialog.modules.get(dialog.selected).cloned() {
                        if dialog.drafts.module != Some(dialog.selected) {
                            dialog.drafts = Drafts::of(dialog.selected, &module);
                        }
                        let page = Page {
                            filter: &mut dialog.filter,
                            drafts: &mut dialog.drafts,
                            catalog: dialog.catalog.as_ref(),
                            error: dialog.error,
                        };
                        ask = module_page(ui, &module, &root, page, &mut open);
                    }
                });
            });
            ui.add_space(10.0);
            let mut close = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if close && dialog.pending.is_some() {
                dialog.pending = None;
                close = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close |= ui::primary_button(ui, tr!("close")).clicked();
            });
            close
        });
        if modal.inner || modal.should_close() || open.is_some() {
            self.project_structure = None;
        }
        if let Some(path) = open {
            self.open_file(path);
        }
        if let Some(ask) = ask {
            self.structure_ask(&ask);
        }
        if apply {
            self.structure_apply();
        }
    }

    /// The text of a build file: that of its editor when it is open, else that on disk.
    fn structure_text(&self, file: &Path) -> Option<String> {
        let canonical = file.canonicalize().ok();
        self.documents
            .iter()
            .find(|d| d.path.is_some() && d.path == canonical)
            .map(|d| d.text.clone())
            .or_else(|| std::fs::read_to_string(file).ok())
    }

    /// Works out a change of the dialog: its preview, or why it is not made.
    fn structure_ask(&mut self, ask: &edit::Ask) {
        let Some(module) =
            (self.project_structure.as_ref()).and_then(|d| d.modules.get(d.selected).cloned())
        else {
            return;
        };
        let before = self.structure_text(&module.build_file);
        let result = match &before {
            Some(text) => edit::change(&module, &self.root, text, ask),
            None => Err(edit::Refusal::Unsupported),
        };
        let Some(dialog) = self.project_structure.as_mut() else {
            return;
        };
        dialog.error = None;
        match result {
            Ok(edit::Outcome::Text(after)) => {
                dialog.pending = Some(Pending {
                    lines: edit::preview(before.as_deref().unwrap_or(""), &after),
                    file: module.build_file,
                    after,
                    command: None,
                });
            }
            Ok(edit::Outcome::Command(command)) => {
                dialog.pending = Some(Pending {
                    lines: Vec::new(),
                    file: module.build_file,
                    after: String::new(),
                    command: Some(command),
                });
            }
            Err(refusal) => {
                dialog.error = Some(match refusal {
                    edit::Refusal::Unchanged => tr!("structure.unchanged"),
                    edit::Refusal::Inherited => tr!("structure.inherited"),
                    edit::Refusal::Unsupported => tr!("structure.unsupported"),
                });
            }
        }
    }

    /// Makes the change of the preview: in the editor of the build file, where it can be
    /// undone, then saved; or runs its command in a new terminal.
    fn structure_apply(&mut self) {
        let Some(pending) = self
            .project_structure
            .as_mut()
            .and_then(|d| d.pending.take())
        else {
            return;
        };
        if let Some(command) = pending.command {
            self.project_structure = None;
            crate::plugins::builtin::Host::run_in_new_terminal(self, command);
            return;
        }
        self.open_file(pending.file.clone());
        let canonical = pending.file.canonicalize().unwrap_or(pending.file.clone());
        let index = self
            .documents
            .iter()
            .position(|d| d.path.as_ref() == Some(&canonical));
        let saved = match index {
            Some(index) => {
                let doc = &mut self.documents[index];
                doc.view.replace_text(&mut doc.text, &pending.after);
                self.save_document(index, false)
            }
            None => std::fs::write(&pending.file, &pending.after).is_ok(),
        };
        let name = pending
            .file
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.status = if saved {
            trf!("structure.changed", file = name)
        } else {
            trf!("structure.not_saved", file = name)
        };
        let root = self.root.clone();
        if let Some(dialog) = self.project_structure.as_mut() {
            dialog.loading = Some(load(root));
        }
    }
}

fn module_list(ui: &mut egui::Ui, dialog: &mut Dialog, root: &Path) {
    let t = ui::theme(ui.ctx());
    if dialog.loading.is_some() && dialog.modules.is_empty() {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(12.0));
            ui.label(RichText::new(tr!("structure.loading")).color(t.text_secondary));
        });
        return;
    }
    if dialog.modules.is_empty() {
        ui.add(
            egui::Label::new(RichText::new(tr!("structure.no_modules")).color(t.text_secondary))
                .wrap(),
        );
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("structure_modules")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, module) in dialog.modules.iter().enumerate() {
                let (rect, response) = ui::row(ui, index == dialog.selected);
                let x = rect.left() + 8.0;
                ui::paint_icon(
                    ui,
                    module.system.icon(),
                    egui::Rect::from_center_size(
                        egui::pos2(x + 7.0, rect.center().y),
                        vec2(14.0, 14.0),
                    ),
                );
                let end = ui::paint_text(
                    ui,
                    rect,
                    x + 20.0,
                    &module.name,
                    t.text,
                    FontId::proportional(13.0),
                );
                let rel = module.rel(root);
                if rel != "." {
                    ui::paint_text(
                        ui,
                        rect,
                        end + 8.0,
                        &rel,
                        t.text_secondary,
                        FontId::proportional(12.0),
                    );
                }
                if response
                    .on_hover_text(format!("{} · {}", module.system.name(), rel))
                    .clicked()
                    && dialog.pending.is_none()
                {
                    dialog.selected = index;
                    dialog.filter.clear();
                    dialog.error = None;
                }
            }
        });
}

/// The preview of a change: the lines of the build file that change, or the command.
fn preview(ui: &mut egui::Ui, pending: &Pending, root: &Path) -> (bool, bool) {
    let t = ui::theme(ui.ctx());
    let rel = pending
        .file
        .strip_prefix(root)
        .unwrap_or(&pending.file)
        .to_string_lossy()
        .replace('\\', "/");
    match &pending.command {
        Some(_) => ui::section(ui, tr!("structure.command_preview")),
        None => ui::section(ui, &trf!("structure.changes_to", file = rel)),
    }
    egui::ScrollArea::both()
        .id_salt("structure_preview")
        .max_height(HEIGHT - 70.0)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            if let Some(command) = &pending.command {
                ui.label(RichText::new(command).monospace());
            }
            for (kind, line) in &pending.lines {
                let color = match kind {
                    '+' => t.added,
                    '-' => t.deleted,
                    _ => t.text_secondary,
                };
                let text = match kind {
                    '…' => "⋯".to_string(),
                    _ => format!("{kind} {line}"),
                };
                ui.label(RichText::new(text).monospace().color(color));
            }
        });
    ui.add_space(8.0);
    let mut ok = false;
    let mut cancel = false;
    ui.horizontal(|ui| {
        let label = match pending.command {
            Some(_) => tr!("structure.run_command"),
            None => tr!("apply"),
        };
        ok = ui::primary_button(ui, label).clicked();
        cancel = ui::button(ui, tr!("cancel")).clicked();
    });
    (ok, cancel)
}

/// What the page of a module edits.
struct Page<'a> {
    filter: &'a mut String,
    drafts: &'a mut Drafts,
    catalog: Option<&'a gradle::catalog::Catalog>,
    error: Option<&'static str>,
}

/// A field of the page with the button that asks for its change.
fn field_with_button(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    width: f32,
    button: &str,
) -> bool {
    let response = ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(width),
    );
    let entered = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    ui::button(ui, button).clicked() || entered
}

fn module_page(
    ui: &mut egui::Ui,
    module: &Module,
    root: &Path,
    page: Page,
    open: &mut Option<PathBuf>,
) -> Option<edit::Ask> {
    let Page {
        filter,
        drafts,
        catalog,
        error,
    } = page;
    let t = ui::theme(ui.ctx());
    let system = module.system;
    let mut ask = None;
    let unknown = || RichText::new(tr!("structure.not_set")).color(t.text_secondary);
    egui::Grid::new("structure_module")
        .num_columns(2)
        .spacing(vec2(16.0, 6.0))
        .show(ui, |ui| {
            ui.label(RichText::new(tr!("structure.name")).color(t.text_secondary));
            ui.label(RichText::new(&module.name).font(ui::semibold(13.0)));
            ui.end_row();
            ui.label(RichText::new(tr!("structure.build_system")).color(t.text_secondary));
            ui.label(system.name());
            ui.end_row();
            ui.label(RichText::new(tr!("structure.folder")).color(t.text_secondary));
            ui.label(module.rel(root));
            ui.end_row();
            ui.label(RichText::new(tr!("structure.build_file")).color(t.text_secondary));
            ui.horizontal(|ui| {
                let name = module
                    .build_file
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default();
                ui.label(name);
                if module.build_file.is_file()
                    && ui::button(ui, tr!("structure.open_build_file")).clicked()
                {
                    *open = Some(module.build_file.clone());
                }
            });
            ui.end_row();
            ui.label(RichText::new(tr!("structure.sdk")).color(t.text_secondary));
            if edit::sdk_editable(system) {
                ui.horizontal(|ui| {
                    let (hint, tip) = match system {
                        System::Cargo => ("1.85", "rust-version"),
                        _ => (">=20", "engines.node"),
                    };
                    if field_with_button(ui, &mut drafts.sdk, hint, 140.0, tr!("apply")) {
                        ask = Some(edit::Ask::Sdk(drafts.sdk.clone()));
                    }
                    if let Some(sdk) = &module.sdk {
                        ui.label(RichText::new(sdk).color(t.text_secondary));
                    }
                    ui.label(RichText::new(tip).small().color(t.text_secondary));
                });
            } else {
                match &module.sdk {
                    Some(sdk) => ui.label(sdk),
                    None => ui.label(unknown()),
                };
            }
            ui.end_row();
            let level = if system == System::Cargo {
                tr!("structure.edition")
            } else {
                tr!("structure.language_level")
            };
            ui.label(RichText::new(level).color(t.text_secondary));
            if edit::level_editable(system) {
                ui.horizontal(|ui| {
                    let hint = if system == System::Cargo {
                        "2024"
                    } else {
                        "21"
                    };
                    if field_with_button(ui, &mut drafts.level, hint, 140.0, tr!("apply")) {
                        ask = Some(edit::Ask::Level(drafts.level.clone()));
                    }
                    if module.level.is_none() {
                        ui.label(unknown());
                    }
                });
            } else {
                match &module.level {
                    Some(level) => ui.label(level),
                    None => ui.label(unknown()),
                };
            }
            ui.end_row();
        });
    if let Some(error) = error {
        ui.add_space(4.0);
        ui.label(RichText::new(error).color(t.error));
    }
    ui.add_space(10.0);
    ui::section(ui, tr!("structure.folders"));
    if module.folders.is_empty() {
        ui.label(RichText::new(tr!("structure.no_folders")).color(t.text_secondary));
    }
    for (kind, rel) in &module.folders {
        ui.horizontal(|ui| {
            ui.add(ui::icon(ui, "folder").fit_to_exact_size(vec2(14.0, 14.0)));
            ui.label(rel);
            ui.label(RichText::new(kind.label()).color(t.text_secondary));
        });
    }
    if edit::folders_editable(system) {
        ui.horizontal(|ui| {
            let button = if system == System::Maven {
                tr!("structure.set_folder")
            } else {
                tr!("structure.add_folder")
            };
            let hint = if drafts.folder_test {
                "src/test/java"
            } else {
                "src/main/java"
            };
            let asked = field_with_button(ui, &mut drafts.folder, hint, 200.0, button);
            ui::checkbox(ui, &mut drafts.folder_test, tr!("structure.tests"));
            if asked {
                ask = Some(edit::Ask::Folder {
                    test: drafts.folder_test,
                    rel: drafts.folder.clone(),
                });
            }
        });
    }
    ui.add_space(10.0);
    ui.horizontal(|ui| {
        ui::section(ui, tr!("structure.libraries"));
        ui.label(
            RichText::new(module.libraries.len().to_string())
                .small()
                .color(t.text_secondary),
        );
    });
    ui.horizontal(|ui| {
        let hint = match system {
            System::Maven | System::Gradle => tr!("structure.coordinates_hint"),
            System::Cargo | System::Node => tr!("structure.package_hint"),
        };
        ui.add(
            egui::TextEdit::singleline(&mut drafts.notation)
                .hint_text(hint)
                .desired_width(230.0),
        );
        ui.add(
            egui::TextEdit::singleline(&mut drafts.version)
                .hint_text(tr!("structure.version"))
                .desired_width(80.0),
        );
        egui::ComboBox::from_id_salt("structure_scope")
            .selected_text(drafts.scope.as_str())
            .width(140.0)
            .show_ui(ui, |ui| {
                for scope in edit::scopes(system) {
                    ui.selectable_value(&mut drafts.scope, scope.to_string(), *scope);
                }
            });
        if ui::button(ui, tr!("structure.add_dependency")).clicked() {
            ask = Some(edit::Ask::Add {
                notation: drafts.notation.clone(),
                version: drafts.version.clone(),
                scope: drafts.scope.clone(),
            });
        }
    });
    if system == System::Gradle
        && let Some(catalog) = catalog
    {
        catalog_section(ui, catalog);
    }
    if module.libraries.is_empty() {
        ui.label(RichText::new(tr!("structure.no_libraries")).color(t.text_secondary));
        return ask;
    }
    ui::search_field(
        ui,
        filter,
        tr!("structure.filter_libraries"),
        ui.available_width(),
    );
    let query = filter.trim().to_lowercase();
    egui::ScrollArea::vertical()
        .id_salt("structure_libraries")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for library in &module.libraries {
                if !query.is_empty()
                    && !library.name.to_lowercase().contains(&query)
                    && !library.version.to_lowercase().contains(&query)
                    && !library.declared.to_lowercase().contains(&query)
                {
                    continue;
                }
                let (rect, response) = ui::row(ui, false);
                let end = ui::paint_text(
                    ui,
                    rect,
                    rect.left() + 8.0,
                    &library.name,
                    t.text,
                    FontId::proportional(13.0),
                );
                let detail = [&library.version, &library.scope, &library.declared]
                    .iter()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(" · ");
                ui::paint_text(
                    ui,
                    rect,
                    end + 8.0,
                    &detail,
                    t.text_secondary,
                    FontId::proportional(12.0),
                );
                response.context_menu(|ui| {
                    ui::menu_begin(ui);
                    if ui::menu_item(ui, None, tr!("structure.remove_dependency"), None, true)
                        .clicked()
                    {
                        ask = Some(edit::Ask::Remove(library.clone()));
                        ui.close();
                    }
                });
            }
        });
    ask
}

/// The version catalog of the build, folded: its libraries, bundles, plugins and versions.
fn catalog_section(ui: &mut egui::Ui, catalog: &gradle::catalog::Catalog) {
    use gradle::catalog::accessor;
    let t = ui::theme(ui.ctx());
    egui::CollapsingHeader::new(tr!("structure.version_catalog"))
        .id_salt("structure_catalog")
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("structure_catalog_rows")
                .max_height(120.0)
                .show(ui, |ui| {
                    let row = |ui: &mut egui::Ui, name: String, detail: String| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(name).monospace());
                            ui.label(RichText::new(detail).color(t.text_secondary));
                        });
                    };
                    for entry in &catalog.libraries {
                        let name = format!("libs.{}", accessor(&entry.alias));
                        row(ui, name, format!("{} {}", entry.module, entry.version));
                    }
                    for (alias, members) in &catalog.bundles {
                        row(
                            ui,
                            format!("libs.bundles.{}", accessor(alias)),
                            members.join(", "),
                        );
                    }
                    for entry in &catalog.plugins {
                        let name = format!("libs.plugins.{}", accessor(&entry.alias));
                        row(ui, name, format!("{} {}", entry.module, entry.version));
                    }
                    for (alias, version) in &catalog.versions {
                        row(
                            ui,
                            format!("libs.versions.{}", accessor(alias)),
                            version.clone(),
                        );
                    }
                });
        });
}

#[cfg(test)]
#[path = "../../test/app/project_structure/tests.rs"]
mod tests;
