//! The version catalog of a Gradle build, `gradle/libs.versions.toml`: its versions, libraries,
//! bundles and plugins, and what a build file means by `libs.groovy.core`,
//! `libs.versions.groovy`, `libs.bundles.groovy` or `libs.plugins.kotlin.jvm`.

use std::path::Path;
use toml_edit::{DocumentMut, Item};

/// The file of the default catalog, `libs`, from the root of the build.
pub const FILE: &str = "gradle/libs.versions.toml";

/// A library or a plugin of the catalog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    /// As the catalog names it: `groovy-core`.
    pub alias: String,
    /// `group:name` for a library, the id for a plugin.
    pub module: String,
    /// The version, the reference of `[versions]` resolved; empty without one (a BOM gives it).
    pub version: String,
}

/// A version catalog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Catalog {
    /// `[versions]`: alias and version.
    pub versions: Vec<(String, String)>,
    pub libraries: Vec<Entry>,
    /// `[bundles]`: alias and the aliases of its libraries.
    pub bundles: Vec<(String, Vec<String>)>,
    pub plugins: Vec<Entry>,
}

/// What a reference to the catalog is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Resolved<'a> {
    Library(&'a Entry),
    /// The libraries of a bundle.
    Bundle(Vec<&'a Entry>),
    Plugin(&'a Entry),
    Version(&'a str),
}

/// The name a build file gives an alias: its `-`, `_` and `.` are dots (`groovy-core` is
/// `groovy.core`).
pub fn accessor(alias: &str) -> String {
    alias.replace(['-', '_'], ".")
}

/// A version as `[versions]` or a library writes it: a string, or a rich version
/// (`{ strictly = "…" }`, `require`, `prefer`).
fn version_of(item: &Item) -> Option<String> {
    if let Some(text) = item.as_str() {
        return Some(text.to_string());
    }
    let table = item.as_table_like()?;
    ["strictly", "require", "prefer"]
        .iter()
        .find_map(|key| table.get(key).and_then(Item::as_str))
        .map(str::to_string)
}

impl Catalog {
    /// The catalog of the build at `root`, when it has one.
    pub fn load(root: &Path) -> Option<Self> {
        Self::parse(&std::fs::read_to_string(root.join(FILE)).ok()?)
    }

    pub fn parse(text: &str) -> Option<Self> {
        let doc = text.parse::<DocumentMut>().ok()?;
        let mut catalog = Self::default();
        if let Some(versions) = doc.get("versions").and_then(Item::as_table_like) {
            for (alias, item) in versions.iter() {
                if let Some(version) = version_of(item) {
                    catalog.versions.push((alias.to_string(), version));
                }
            }
        }
        // `version = "1.0"`, `version.ref = "x"`, `version = { ref = "x" }`, or a rich version.
        let version = |item: &Item, catalog: &Catalog| -> String {
            let Some(version) = item.get("version") else {
                return String::new();
            };
            if let Some(name) = version.get("ref").and_then(Item::as_str) {
                return catalog.version(name).unwrap_or_default().to_string();
            }
            version_of(version).unwrap_or_default()
        };
        if let Some(libraries) = doc.get("libraries").and_then(Item::as_table_like) {
            for (alias, item) in libraries.iter() {
                let entry = if let Some(text) = item.as_str() {
                    // `group:name:version`, or `group:name`.
                    let mut parts = text.splitn(3, ':');
                    let (group, name, version) = (parts.next(), parts.next(), parts.next());
                    Entry {
                        alias: alias.to_string(),
                        module: format!("{}:{}", group.unwrap_or(""), name.unwrap_or("")),
                        version: version.unwrap_or("").to_string(),
                    }
                } else {
                    let get = |key: &str| item.get(key).and_then(Item::as_str);
                    let module = match (get("module"), get("group"), get("name")) {
                        (Some(module), _, _) => module.to_string(),
                        (None, Some(group), Some(name)) => format!("{group}:{name}"),
                        _ => continue,
                    };
                    Entry {
                        alias: alias.to_string(),
                        module,
                        version: version(item, &catalog),
                    }
                };
                catalog.libraries.push(entry);
            }
        }
        if let Some(bundles) = doc.get("bundles").and_then(Item::as_table_like) {
            for (alias, item) in bundles.iter() {
                let members = (item.as_array().into_iter().flatten())
                    .filter_map(|v| v.as_str())
                    .map(str::to_string)
                    .collect();
                catalog.bundles.push((alias.to_string(), members));
            }
        }
        if let Some(plugins) = doc.get("plugins").and_then(Item::as_table_like) {
            for (alias, item) in plugins.iter() {
                let entry = if let Some(text) = item.as_str() {
                    let (id, version) = text.split_once(':').unwrap_or((text, ""));
                    Entry {
                        alias: alias.to_string(),
                        module: id.to_string(),
                        version: version.to_string(),
                    }
                } else {
                    let Some(id) = item.get("id").and_then(Item::as_str) else {
                        continue;
                    };
                    Entry {
                        alias: alias.to_string(),
                        module: id.to_string(),
                        version: version(item, &catalog),
                    }
                };
                catalog.plugins.push(entry);
            }
        }
        Some(catalog)
    }

    /// A version of `[versions]`, by its alias.
    pub fn version(&self, alias: &str) -> Option<&str> {
        (self.versions.iter())
            .find(|(name, _)| name == alias || accessor(name) == accessor(alias))
            .map(|(_, version)| version.as_str())
    }

    /// A library, by its alias or the name a build file gives it.
    pub fn library(&self, alias: &str) -> Option<&Entry> {
        let wanted = accessor(alias);
        (self.libraries.iter()).find(|e| accessor(&e.alias) == wanted)
    }

    /// What a reference of a build file names: `libs.groovy.core`, `libs.bundles.groovy`,
    /// `libs.plugins.kotlin.jvm`, `libs.versions.groovy` (a trailing `.get()` is left out).
    pub fn resolve(&self, reference: &str) -> Option<Resolved<'_>> {
        let path = reference.trim().strip_prefix("libs.")?;
        let path = path.strip_suffix(".get()").unwrap_or(path);
        if let Some(name) = path.strip_prefix("versions.") {
            return self.version(name).map(Resolved::Version);
        }
        if let Some(name) = path.strip_prefix("bundles.") {
            let (_, members) = (self.bundles.iter()).find(|(alias, _)| accessor(alias) == name)?;
            return Some(Resolved::Bundle(
                members.iter().filter_map(|m| self.library(m)).collect(),
            ));
        }
        if let Some(name) = path.strip_prefix("plugins.") {
            return (self.plugins.iter())
                .find(|e| accessor(&e.alias) == name)
                .map(Resolved::Plugin);
        }
        self.library(path).map(Resolved::Library)
    }

    /// Whether it has nothing.
    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
            && self.libraries.is_empty()
            && self.bundles.is_empty()
            && self.plugins.is_empty()
    }
}

impl super::GradlePlugin {
    /// The Version Catalog node of the root project: the versions, libraries, bundles and
    /// plugins of `gradle/libs.versions.toml`, each with what it resolves to.
    pub(super) fn catalog_node(&mut self, ui: &mut eframe::egui::Ui) {
        let Some(catalog) = self.catalog.clone() else {
            return;
        };
        let key = ":#catalog";
        let (response, open) =
            self.node(ui, key, 1, None, tr!("gradle.version_catalog"), FILE, true);
        response.on_hover_text(FILE);
        if !open {
            return;
        }
        let entry = |e: &Entry| (accessor(&e.alias), format!("{} {}", e.module, e.version));
        let versions: Vec<(String, String)> = (catalog.versions.iter())
            .map(|(alias, version)| (format!("versions.{}", accessor(alias)), version.clone()))
            .collect();
        let libraries: Vec<(String, String)> = catalog.libraries.iter().map(entry).collect();
        let bundles: Vec<(String, String)> = (catalog.bundles.iter())
            .map(|(alias, members)| (format!("bundles.{}", accessor(alias)), members.join(", ")))
            .collect();
        let plugins: Vec<(String, String)> = (catalog.plugins.iter())
            .map(|e| {
                let (name, detail) = entry(e);
                (format!("plugins.{name}"), detail)
            })
            .collect();
        let sections = [
            ("versions", tr!("gradle.catalog_versions"), versions),
            ("libraries", tr!("gradle.catalog_libraries"), libraries),
            ("bundles", tr!("gradle.catalog_bundles"), bundles),
            ("plugins", tr!("gradle.catalog_plugins"), plugins),
        ];
        for (id, label, rows) in sections {
            if rows.is_empty() {
                continue;
            }
            let section = format!("{key}#{id}");
            let count = rows.len().to_string();
            let (_, open) = self.node(ui, &section, 2, None, label, &count, true);
            if !open {
                continue;
            }
            for (name, detail) in rows {
                let row = format!("{section}#{name}");
                let (response, _) = self.node(
                    ui,
                    &row,
                    3,
                    None,
                    &format!("libs.{name}"),
                    detail.trim(),
                    false,
                );
                response.on_hover_text(detail.trim());
            }
        }
    }
}

#[cfg(test)]
#[path = "../../../../test/plugins/builtins/gradle/catalog/tests.rs"]
mod tests;
