//! The changes Project Structure makes to the build files: the language level, the SDK, a
//! dependency added or removed, a source or test folder. Each one is a small edit of the text
//! as it is, its formatting and its comments kept: the value of a tag, a line added or taken
//! out, a key of `Cargo.toml` through `toml_edit`. `None` when the file says nothing that can be
//! changed so, or would not change.

use super::{Library, Module, System};
use regex::Regex;
use std::path::Path;
use toml_edit::{DocumentMut, Item, Table, Value};

// ---- Text --------------------------------------------------------------------------------

/// The start of the line holding `at`.
fn line_start(text: &str, at: usize) -> usize {
    text[..at].rfind('\n').map_or(0, |i| i + 1)
}

/// The end of the line holding `at`, after its line break.
fn line_end(text: &str, at: usize) -> usize {
    text[at..].find('\n').map_or(text.len(), |i| at + i + 1)
}

/// The blanks that start the line holding `at`.
fn indent_at(text: &str, at: usize) -> &str {
    let start = line_start(text, at);
    let line = &text[start..];
    &line[..line.len() - line.trim_start_matches([' ', '\t']).len()]
}

/// The line break of the file: `\r\n` when it has one.
fn newline(text: &str) -> &'static str {
    if text.contains("\r\n") { "\r\n" } else { "\n" }
}

/// The indentation of one level: that of the first indented line, else four spaces.
fn unit(text: &str) -> String {
    text.lines()
        .map(|l| &l[..l.len() - l.trim_start_matches([' ', '\t']).len()])
        .find(|indent| !indent.is_empty() && !indent.contains(['\r', '\n']))
        .map_or_else(|| "    ".to_string(), str::to_string)
}

/// Whether `at` is inside one of the ranges.
fn inside(ranges: &[(usize, usize)], at: usize) -> bool {
    ranges.iter().any(|(start, end)| *start <= at && at < *end)
}

/// The ranges of the elements `<tag>…</tag>` of an XML text, nested ones as they come.
fn elements(text: &str, tag: &str) -> Vec<(usize, usize)> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(start) = text[from..].find(&open).map(|i| from + i) {
        let Some(end) = text[start..].find(&close).map(|i| start + i + close.len()) else {
            break;
        };
        out.push((start, end));
        from = start + open.len();
    }
    out
}

// ---- Maven -------------------------------------------------------------------------------

/// The parts of a pom that are not the project itself: its dependencies there are not those
/// of the module.
fn pom_elsewhere(text: &str) -> Vec<(usize, usize)> {
    [
        "dependencyManagement",
        "build",
        "profiles",
        "plugin",
        "reporting",
    ]
    .iter()
    .flat_map(|tag| elements(text, tag))
    .collect()
}

/// The values of the properties and settings of a pom named `names` replaced by `value`, in
/// every place they are. How many were.
fn replace_tags(text: &mut String, names: &[&str], value: &str) -> usize {
    let mut count = 0;
    for name in names {
        let pattern = format!(r"(<{0}>)\s*([^<]*?)\s*(</{0}>)", regex::escape(name));
        let Ok(re) = Regex::new(&pattern) else {
            continue;
        };
        count += re.find_iter(text).count();
        *text = re
            .replace_all(text, |c: &regex::Captures| {
                format!("{}{value}{}", &c[1], &c[3])
            })
            .into_owned();
    }
    count
}

/// Gives a pom the Java release `level`: the settings of the compiler plugin and the
/// properties that say it (`maven.compiler.release`, `source`, `target`, `java.version`), or a
/// `maven.compiler.release` property when none does.
pub fn pom_set_level(text: &str, level: &str) -> Option<String> {
    let level = level.trim();
    if level.is_empty() {
        return None;
    }
    let mut out = text.to_string();
    // A setting of the plugin that names a property: the property is changed.
    let mut properties = vec![
        "maven.compiler.release".to_string(),
        "maven.compiler.source".to_string(),
        "maven.compiler.target".to_string(),
        "java.version".to_string(),
    ];
    if let Some(start) = text.find("<artifactId>maven-compiler-plugin</artifactId>") {
        let end = text[start..]
            .find("</plugin>")
            .map_or(text.len(), |i| start + i);
        let plugin = &text[start..end];
        let setting = Regex::new(r"<(release|source|target)>\s*([^<]*?)\s*</").ok()?;
        let mut literal = false;
        for caps in setting.captures_iter(plugin) {
            match caps[2].strip_prefix("${").and_then(|v| v.strip_suffix('}')) {
                Some(property) => properties.push(property.to_string()),
                None => literal = true,
            }
        }
        if literal {
            let mut changed = plugin.to_string();
            let re = Regex::new(r"(<(release|source|target)>)\s*([^<$]*?)\s*(</)").ok()?;
            changed = re
                .replace_all(&changed, |c: &regex::Captures| {
                    format!("{}{level}{}", &c[1], &c[4])
                })
                .into_owned();
            out.replace_range(start..end, &changed);
        }
    }
    let names: Vec<&str> = properties.iter().map(String::as_str).collect();
    replace_tags(&mut out, &names, level);
    if out == text && pom_level_said(text) {
        return None;
    }
    if !pom_level_said(text) {
        out = pom_add_property(&out, "maven.compiler.release", level);
    }
    (out != text).then_some(out)
}

/// Whether a pom says its Java release somewhere.
fn pom_level_said(text: &str) -> bool {
    super::pom_java_level(text).is_some()
}

/// Adds a property to the `<properties>` of a pom, which is made when it has none.
pub fn pom_add_property(text: &str, name: &str, value: &str) -> String {
    let (nl, unit) = (newline(text), unit(text));
    let elsewhere = pom_elsewhere(text);
    let section = elements(text, "properties")
        .into_iter()
        .find(|(start, _)| !inside(&elsewhere, *start));
    if let Some((start, end)) = section {
        let close = end - "</properties>".len();
        let indent = format!("{}{unit}", indent_at(text, start));
        let line = format!("{indent}<{name}>{value}</{name}>{nl}");
        return insert_before_close(text, close, &line, nl);
    }
    let block = format!(
        "{unit}<properties>{nl}{unit}{unit}<{name}>{value}</{name}>{nl}{unit}</properties>{nl}"
    );
    pom_insert_section(
        text,
        &block,
        &["dependencyManagement", "dependencies", "build"],
    )
}

/// Inserts `lines` (whole lines) before the closing tag at `close`: on the line before it, or
/// on a line of its own when the tag closes a line that has more.
fn insert_before_close(text: &str, close: usize, lines: &str, nl: &str) -> String {
    let start = line_start(text, close);
    let mut out = text.to_string();
    if text[start..close].trim().is_empty() {
        out.insert_str(start, lines);
    } else {
        let indent = indent_at(text, close).to_string();
        out.insert_str(close, &format!("{nl}{lines}{indent}"));
    }
    out
}

/// Inserts a section of the project before the first of `before` it has, else before
/// `</project>`.
fn pom_insert_section(text: &str, block: &str, before: &[&str]) -> String {
    let elsewhere: Vec<(usize, usize)> = ["profiles", "plugin", "dependencyManagement", "build"]
        .iter()
        .flat_map(|tag| elements(text, tag))
        .collect();
    let at = before
        .iter()
        .filter_map(|tag| {
            let open = format!("<{tag}>");
            text.match_indices(&open)
                .map(|(i, _)| i)
                .find(|i| !elsewhere.iter().any(|(s, e)| s < i && *i < *e))
        })
        .min()
        .or_else(|| text.rfind("</project>"));
    let Some(at) = at else {
        return text.to_string();
    };
    let start = line_start(text, at);
    let mut out = text.to_string();
    if text[start..at].trim().is_empty() {
        out.insert_str(start, block);
    } else {
        let nl = newline(text);
        out.insert_str(at, &format!("{nl}{block}"));
    }
    out
}

/// The `<dependencies>` of the project itself: the range of its content.
fn pom_dependencies(text: &str) -> Option<(usize, usize)> {
    let elsewhere = pom_elsewhere(text);
    elements(text, "dependencies")
        .into_iter()
        .find(|(start, _)| !inside(&elsewhere, *start))
}

/// Adds a dependency to the project of a pom; a scope of `compile` is not written.
pub fn pom_add_dependency(
    text: &str,
    group: &str,
    artifact: &str,
    version: &str,
    scope: &str,
) -> Option<String> {
    if group.is_empty() || artifact.is_empty() {
        return None;
    }
    if pom_find_dependency(text, group, artifact).is_some() {
        return None;
    }
    let (nl, unit) = (newline(text), unit(text));
    let lines = |indent: &str| {
        let inner = format!("{indent}{unit}");
        let mut out = format!("{indent}<dependency>{nl}");
        out += &format!("{inner}<groupId>{group}</groupId>{nl}");
        out += &format!("{inner}<artifactId>{artifact}</artifactId>{nl}");
        if !version.is_empty() {
            out += &format!("{inner}<version>{version}</version>{nl}");
        }
        if !scope.is_empty() && scope != "compile" {
            out += &format!("{inner}<scope>{scope}</scope>{nl}");
        }
        out + &format!("{indent}</dependency>{nl}")
    };
    if let Some((start, end)) = pom_dependencies(text) {
        let close = end - "</dependencies>".len();
        let indent = format!("{}{unit}", indent_at(text, start));
        return Some(insert_before_close(text, close, &lines(&indent), nl));
    }
    let block = format!(
        "{unit}<dependencies>{nl}{}{unit}</dependencies>{nl}",
        lines(&format!("{unit}{unit}"))
    );
    Some(pom_insert_section(text, &block, &["build"]))
}

/// The range of the `<dependency>` of the project with this group and artifact.
fn pom_find_dependency(text: &str, group: &str, artifact: &str) -> Option<(usize, usize)> {
    let (start, end) = pom_dependencies(text)?;
    let tag = |name: &str, value: &str| {
        Regex::new(&format!(r"<{name}>\s*{}\s*</{name}>", regex::escape(value))).ok()
    };
    let (group, artifact) = (tag("groupId", group)?, tag("artifactId", artifact)?);
    elements(&text[start..end], "dependency")
        .into_iter()
        .map(|(s, e)| (start + s, start + e))
        .find(|(s, e)| group.is_match(&text[*s..*e]) && artifact.is_match(&text[*s..*e]))
}

/// Takes a dependency out of the project of a pom, with its lines.
pub fn pom_remove_dependency(text: &str, group: &str, artifact: &str) -> Option<String> {
    let (start, end) = pom_find_dependency(text, group, artifact)?;
    let from = line_start(text, start);
    let (from, to) = if text[from..start].trim().is_empty()
        && text[end..line_end(text, end)].trim().is_empty()
    {
        (from, line_end(text, end))
    } else {
        (start, end)
    };
    let mut out = text.to_string();
    out.replace_range(from..to, "");
    Some(out)
}

/// Sets the source folder (`sourceDirectory`) or the test one (`testSourceDirectory`) of a
/// pom, in its `<build>`, which is made when it has none.
pub fn pom_set_folder(text: &str, test: bool, rel: &str) -> Option<String> {
    let rel = rel.trim().trim_end_matches(['/', '\\']);
    if rel.is_empty() {
        return None;
    }
    let tag = if test {
        "testSourceDirectory"
    } else {
        "sourceDirectory"
    };
    let mut out = text.to_string();
    if replace_tags(&mut out, &[tag], rel) > 0 {
        return (out != text).then_some(out);
    }
    let (nl, unit) = (newline(text), unit(text));
    let builds: Vec<(usize, usize)> = elements(text, "build");
    let profiles = elements(text, "profiles");
    if let Some((start, _)) = builds.iter().find(|(s, _)| !inside(&profiles, *s)) {
        let indent = format!("{}{unit}", indent_at(text, *start));
        let after = line_end(text, *start);
        let line = format!("{indent}<{tag}>{rel}</{tag}>{nl}");
        // `<build>` alone on its line: the folder goes on the next one.
        if text[*start + "<build>".len()..after].trim().is_empty() {
            out.insert_str(after, &line);
        } else {
            out.insert_str(*start + "<build>".len(), &format!("{nl}{line}"));
        }
        return Some(out);
    }
    let block = format!("{unit}<build>{nl}{unit}{unit}<{tag}>{rel}</{tag}>{nl}{unit}</build>{nl}");
    Some(pom_insert_section(text, &block, &["profiles"]))
}

// ---- Gradle ------------------------------------------------------------------------------

/// The major version of Java a level names: `1.8` is 8.
fn java_major(level: &str) -> String {
    let level = level.trim();
    level.strip_prefix("1.").unwrap_or(level).to_string()
}

/// Gives a build file the Java `level`: its toolchain, its `sourceCompatibility` and
/// `targetCompatibility`, its `release`; a `java { toolchain }` block when it says none.
pub fn gradle_set_level(text: &str, level: &str) -> Option<String> {
    let level = level.trim();
    if level.is_empty() {
        return None;
    }
    let major = java_major(level);
    let mut out = text.to_string();
    let mut found = false;
    let toolchain = Regex::new(r"(JavaLanguageVersion\.of\(\s*|jvmToolchain\(\s*)\d+").ok()?;
    found |= toolchain.is_match(&out);
    out = toolchain
        .replace_all(&out, |c: &regex::Captures| format!("{}{major}", &c[1]))
        .into_owned();
    let compatibility = Regex::new(
        r#"((?:sourceCompatibility|targetCompatibility)\s*=\s*)(JavaVersion\.VERSION_[\d_]+|JavaVersion\.toVersion\(\s*["']?[\d.]+["']?\s*\)|"[\d.]+"|'[\d.]+'|[\d.]+)"#,
    )
    .ok()?;
    found |= compatibility.is_match(&out);
    out = compatibility
        .replace_all(&out, |c: &regex::Captures| {
            let old = &c[2];
            let new = if old.starts_with("JavaVersion.VERSION_") {
                format!("JavaVersion.VERSION_{}", level.replace('.', "_"))
            } else if old.starts_with("JavaVersion.toVersion") {
                format!("JavaVersion.toVersion(\"{level}\")")
            } else if old.starts_with('"') {
                format!("\"{level}\"")
            } else if old.starts_with('\'') {
                format!("'{level}'")
            } else {
                level.to_string()
            };
            format!("{}{new}", &c[1])
        })
        .into_owned();
    let release = Regex::new(r"(\brelease(?:\.set\(\s*|\s*=\s*))\d+").ok()?;
    found |= release.is_match(&out);
    out = release
        .replace_all(&out, |c: &regex::Captures| format!("{}{major}", &c[1]))
        .into_owned();
    if !found {
        let nl = newline(text);
        let unit = unit(text);
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(nl);
        }
        out.push_str(&format!(
            "{nl}java {{{nl}{unit}toolchain {{{nl}{unit}{unit}languageVersion.set(JavaLanguageVersion.of({major})){nl}{unit}}}{nl}}}{nl}"
        ));
    }
    (out != text).then_some(out)
}

/// The braces of a build file at depth 0: `(name, open, close)` of the blocks `name { … }`,
/// strings and comments left out.
fn gradle_blocks(text: &str) -> Vec<(String, usize, usize)> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut stack: Vec<(String, usize)> = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'/' if bytes.get(i + 1) == Some(&b'/') => {
                i = line_end(text, i);
                continue;
            }
            b'/' if bytes.get(i + 1) == Some(&b'*') => {
                i = text[i + 2..]
                    .find("*/")
                    .map_or(bytes.len(), |e| i + 2 + e + 2);
                continue;
            }
            quote @ (b'"' | b'\'') => {
                i += 1;
                while i < bytes.len() && bytes[i] != quote {
                    i += if bytes[i] == b'\\' { 2 } else { 1 };
                }
            }
            b'{' => {
                let before = text[..i].trim_end();
                let name = before
                    .rsplit(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.'))
                    .next()
                    .unwrap_or("")
                    .to_string();
                stack.push((name, i));
            }
            b'}' => {
                if let Some((name, open)) = stack.pop()
                    && stack.is_empty()
                {
                    out.push((name, open, i));
                }
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The `dependencies { … }` of the project itself (not the one of `buildscript`).
fn gradle_dependencies(text: &str) -> Option<(usize, usize)> {
    gradle_blocks(text)
        .into_iter()
        .find(|(name, ..)| name == "dependencies")
        .map(|(_, open, close)| (open, close))
}

/// The line of a dependency as the build file writes them: `implementation("g:a:v")` in
/// Kotlin, `implementation 'g:a:v'` in Groovy; a reference to the catalog is not quoted.
pub fn gradle_dependency_line(configuration: &str, notation: &str, kotlin: bool) -> String {
    let catalog = notation.starts_with("libs.");
    match (kotlin, catalog) {
        (true, true) => format!("{configuration}({notation})"),
        (true, false) => format!("{configuration}(\"{notation}\")"),
        (false, true) => format!("{configuration} {notation}"),
        (false, false) => format!("{configuration} '{notation}'"),
    }
}

/// Adds a dependency at the end of `dependencies { … }`, which is made when there is none.
pub fn gradle_add_dependency(
    text: &str,
    configuration: &str,
    notation: &str,
    kotlin: bool,
) -> Option<String> {
    let (configuration, notation) = (configuration.trim(), notation.trim());
    if configuration.is_empty() || notation.is_empty() {
        return None;
    }
    let (nl, unit) = (newline(text), unit(text));
    let line = gradle_dependency_line(configuration, notation, kotlin);
    let mut out = text.to_string();
    let Some((open, close)) = gradle_dependencies(text) else {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(nl);
        }
        out.push_str(&format!("{nl}dependencies {{{nl}{unit}{line}{nl}}}{nl}"));
        return Some(out);
    };
    // As indented as the dependencies there, else one level more than the block.
    let body = &text[open + 1..close];
    let indent = body
        .lines()
        .find(|l| !l.trim().is_empty())
        .map(|l| l[..l.len() - l.trim_start().len()].to_string())
        .unwrap_or_else(|| format!("{}{unit}", indent_at(text, open)));
    let entry = format!("{indent}{line}{nl}");
    Some(insert_before_close(text, close, &entry, nl))
}

/// Whether a line of `dependencies { … }` names `name`: `group:artifact` quoted,
/// `project(":path")`, or a reference to the catalog (`libs.junit`, not `libs.junit.jupiter`).
fn names_dependency(line: &str, name: &str) -> bool {
    if let Some(path) = name.strip_prefix("project ") {
        return line.contains("project(")
            && (line.contains(&format!("\"{path}\"")) || line.contains(&format!("'{path}'")));
    }
    if name.starts_with("libs.") {
        return Regex::new(&format!(r"{}(?:[^\w.]|$)", regex::escape(name)))
            .is_ok_and(|re| re.is_match(line));
    }
    // `group:artifact`, then its version or the end of the string.
    ['"', '\''].iter().any(|quote| {
        line.contains(&format!("{quote}{name}:")) || line.contains(&format!("{quote}{name}{quote}"))
    })
}

/// Takes the line of a dependency out of `dependencies { … }`: the line of its configuration
/// that names it, by its name or as the build file wrote it (its reference to the catalog).
pub fn gradle_remove_dependency(text: &str, library: &Library) -> Option<String> {
    let (open, close) = gradle_dependencies(text)?;
    let mut at = line_end(text, open);
    while at < close {
        let end = line_end(text, at);
        let line = &text[at..end.min(close)];
        let named = [library.name.as_str(), library.declared.as_str()]
            .iter()
            .any(|name| !name.is_empty() && names_dependency(line, name));
        if named && line.trim_start().starts_with(library.scope.as_str()) {
            let mut out = text.to_string();
            out.replace_range(at..end.min(close), "");
            return Some(out);
        }
        at = end;
    }
    None
}

/// Adds a source folder (or a test one) to a build file: `sourceSets { main { java.srcDir } }`.
pub fn gradle_add_folder(text: &str, test: bool, rel: &str) -> Option<String> {
    let rel = rel.trim().trim_end_matches(['/', '\\']);
    if rel.is_empty() {
        return None;
    }
    let (nl, unit) = (newline(text), unit(text));
    let set = if test { "test" } else { "main" };
    let mut out = text.to_string();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(nl);
    }
    out.push_str(&format!(
        "{nl}sourceSets {{{nl}{unit}{set} {{{nl}{unit}{unit}java.srcDir(\"{rel}\"){nl}{unit}}}{nl}}}{nl}"
    ));
    Some(out)
}

// ---- Cargo -------------------------------------------------------------------------------

/// Why a key of `[package]` cannot be changed here: it is the workspace's.
#[derive(Debug, PartialEq, Eq)]
pub enum CargoError {
    /// Not a TOML file, or no `[package]`.
    Unreadable,
    /// `key.workspace = true`: the root `Cargo.toml` says it.
    Inherited,
}

/// Sets a key of `[package]` of a `Cargo.toml`: `edition`, `rust-version`.
pub fn cargo_set_package(text: &str, key: &str, value: &str) -> Result<String, CargoError> {
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|_| CargoError::Unreadable)?;
    let package = doc
        .get_mut("package")
        .and_then(Item::as_table_like_mut)
        .ok_or(CargoError::Unreadable)?;
    if package
        .get(key)
        .and_then(|k| k.get("workspace"))
        .and_then(Item::as_bool)
        .unwrap_or(false)
    {
        return Err(CargoError::Inherited);
    }
    // In place, with the spaces and the comment of the value it replaces.
    match package.get_mut(key).and_then(Item::as_value_mut) {
        Some(old) => {
            let decor = old.decor().clone();
            *old = Value::from(value.trim());
            *old.decor_mut() = decor;
        }
        None => {
            package.insert(key, toml_edit::value(value.trim()));
        }
    }
    Ok(doc.to_string())
}

/// The table of a scope of the structure: `normal`, `dev`, `build`.
pub fn cargo_table(scope: &str) -> &'static str {
    match scope {
        "dev" => "dev-dependencies",
        "build" => "build-dependencies",
        _ => "dependencies",
    }
}

/// Adds `name = "version"` to a table of dependencies, which is made when there is none.
pub fn cargo_add_dependency(text: &str, name: &str, version: &str, scope: &str) -> Option<String> {
    let (name, version) = (name.trim(), version.trim());
    if name.is_empty() {
        return None;
    }
    let mut doc = text.parse::<DocumentMut>().ok()?;
    let table = doc
        .entry(cargo_table(scope))
        .or_insert_with(|| Item::Table(Table::new()))
        .as_table_like_mut()?;
    if table.contains_key(name) {
        return None;
    }
    let version = if version.is_empty() { "*" } else { version };
    table.insert(name, toml_edit::value(version));
    Some(doc.to_string())
}

/// Takes a dependency out of its table, or out of the one of a `[target.…]`.
pub fn cargo_remove_dependency(text: &str, name: &str, scope: &str) -> Option<String> {
    let mut doc = text.parse::<DocumentMut>().ok()?;
    let key = cargo_table(scope);
    let removed = doc
        .get_mut(key)
        .and_then(Item::as_table_like_mut)
        .and_then(|t| t.remove(name))
        .is_some()
        || doc
            .get_mut("target")
            .and_then(Item::as_table_like_mut)
            .is_some_and(|targets| {
                targets.iter_mut().any(|(_, target)| {
                    (target.get_mut(key))
                        .and_then(Item::as_table_like_mut)
                        .and_then(|t| t.remove(name))
                        .is_some()
                })
            });
    removed.then(|| doc.to_string())
}

// ---- Node.js -----------------------------------------------------------------------------

/// The `}` that closes the `{` at `open` of a JSON text, strings left out.
fn json_close(text: &str, open: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut string = false;
    let mut escaped = false;
    for (i, c) in text[open..].char_indices() {
        if string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(open + i);
                }
            }
            _ => {}
        }
    }
    None
}

/// Sets `engines.node` of a `package.json`; `engines` is added at the end when it has none.
pub fn node_set_engines(text: &str, version: &str) -> Option<String> {
    let version = version.trim();
    if version.is_empty() || serde_json::from_str::<serde_json::Value>(text).is_err() {
        return None;
    }
    let (nl, unit) = (newline(text), unit(text));
    let quoted = serde_json::to_string(version).ok()?;
    let top = text.find('{')?;
    let end = json_close(text, top)?;
    let engines = Regex::new(r#""engines"\s*:\s*\{"#).ok()?;
    let mut out = text.to_string();
    if let Some(found) = engines.find(&text[top + 1..end]) {
        let open = top + 1 + found.end() - 1;
        let close = json_close(text, open)?;
        let node = Regex::new(r#"("node"\s*:\s*)"(?:[^"\\]|\\.)*""#).ok()?;
        if let Some(caps) = node.captures(&text[open..close]) {
            let whole = caps.get(0)?;
            let replaced = format!("{}{quoted}", &caps[1]);
            out.replace_range(open + whole.start()..open + whole.end(), &replaced);
        } else if text[open + 1..close].trim().is_empty() {
            out.replace_range(open + 1..close, &format!("\"node\": {quoted}"));
        } else {
            let indent = format!("{}{unit}", indent_at(text, open));
            out.insert_str(open + 1, &format!("{nl}{indent}\"node\": {quoted},"));
        }
    } else {
        // At the end: after the last value, a comma.
        let last = text[top + 1..end].trim_end();
        let after = top + 1 + last.len();
        let comma = if last.trim().is_empty() { "" } else { "," };
        let block = format!(
            "{comma}{nl}{unit}\"engines\": {{{nl}{unit}{unit}\"node\": {quoted}{nl}{unit}}}"
        );
        out.insert_str(after, &block);
    }
    serde_json::from_str::<serde_json::Value>(&out).ok()?;
    (out != text).then_some(out)
}

/// The package manager of a Node.js package: that of the lock file of its folder or of the
/// root of the project.
pub fn node_manager(dir: &Path, root: &Path) -> &'static str {
    for folder in [dir, root] {
        for (lock, manager) in [
            ("pnpm-lock.yaml", "pnpm"),
            ("yarn.lock", "yarn"),
            ("bun.lockb", "bun"),
            ("bun.lock", "bun"),
            ("package-lock.json", "npm"),
        ] {
            if folder.join(lock).is_file() {
                return manager;
            }
        }
    }
    "npm"
}

/// The command that adds a package to a Node.js package (`dev`: a development dependency), or
/// takes it out, with its package manager, in its folder.
pub fn node_command(manager: &str, dir: &Path, package: &str, dev: bool, remove: bool) -> String {
    let dir = dir.display().to_string();
    let quoted = if dir.contains(' ') {
        format!("\"{dir}\"")
    } else {
        dir
    };
    let package = package.trim();
    match (manager, remove) {
        ("pnpm", false) => {
            let flag = if dev { " -D" } else { "" };
            format!("pnpm --dir {quoted} add{flag} {package}")
        }
        ("pnpm", true) => format!("pnpm --dir {quoted} remove {package}"),
        ("yarn", false) => {
            let flag = if dev { " -D" } else { "" };
            format!("yarn --cwd {quoted} add{flag} {package}")
        }
        ("yarn", true) => format!("yarn --cwd {quoted} remove {package}"),
        ("bun", false) => {
            let flag = if dev { " -d" } else { "" };
            format!("bun add --cwd {quoted}{flag} {package}")
        }
        ("bun", true) => format!("bun remove --cwd {quoted} {package}"),
        (_, false) => {
            let flag = if dev { " --save-dev" } else { "" };
            format!("npm install --prefix {quoted}{flag} {package}")
        }
        (_, true) => format!("npm uninstall --prefix {quoted} {package}"),
    }
}

/// The lines that changed, for the preview: `(kind, line)` with `-`, `+` or ` ` (the context,
/// two lines around each change), and `…` between distant changes.
pub fn preview(before: &str, after: &str) -> Vec<(char, String)> {
    let diff = similar::TextDiff::from_lines(before, after);
    let mut out = Vec::new();
    for (index, group) in diff.grouped_ops(2).iter().enumerate() {
        if index > 0 {
            out.push(('…', String::new()));
        }
        for op in group {
            for change in diff.iter_changes(op) {
                let kind = match change.tag() {
                    similar::ChangeTag::Delete => '-',
                    similar::ChangeTag::Insert => '+',
                    similar::ChangeTag::Equal => ' ',
                };
                let line = change.value().trim_end_matches(['\r', '\n']).to_string();
                out.push((kind, line));
            }
        }
    }
    out
}

// ---- The changes of the dialog -----------------------------------------------------------

/// A change asked in Project Structure, for the build file of a module.
#[derive(Clone, Debug, PartialEq)]
pub enum Ask {
    /// The Java release, the edition of Rust.
    Level(String),
    /// The `rust-version` of a package, the `engines.node` of a `package.json`.
    Sdk(String),
    /// `group:artifact[:version]`, a reference to the catalog, the name of a crate or a package.
    Add {
        notation: String,
        version: String,
        scope: String,
    },
    Remove(Library),
    Folder {
        test: bool,
        rel: String,
    },
}

/// What a change does: a new text of the build file, or a command (the package manager of
/// Node.js changes `package.json` and the lock file itself).
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Text(String),
    Command(String),
}

/// Why a change is not made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The build file already says so, or does not have what is taken out.
    Unchanged,
    /// The workspace says it (`edition.workspace = true`).
    Inherited,
    /// The build has nothing to say it in.
    Unsupported,
}

/// Whether the language level of a module can be changed here.
pub fn level_editable(system: System) -> bool {
    matches!(system, System::Maven | System::Gradle | System::Cargo)
}

/// Whether the SDK of a module can be changed here: the `rust-version` of a crate, the
/// `engines` of a package. The Java toolchain of Gradle goes with the language level.
pub fn sdk_editable(system: System) -> bool {
    matches!(system, System::Cargo | System::Node)
}

/// Whether source folders can be given to a module.
pub fn folders_editable(system: System) -> bool {
    matches!(system, System::Maven | System::Gradle)
}

/// The scopes a dependency can be added with, the first the default.
pub fn scopes(system: System) -> &'static [&'static str] {
    match system {
        System::Maven => &["compile", "provided", "runtime", "test"],
        System::Gradle => &[
            "implementation",
            "api",
            "compileOnly",
            "runtimeOnly",
            "testImplementation",
            "testCompileOnly",
            "testRuntimeOnly",
            "annotationProcessor",
        ],
        System::Cargo => &["normal", "dev", "build"],
        System::Node => &["prod", "dev"],
    }
}

/// The SDK of a module as its field starts: what the build file writes.
pub fn sdk_draft(module: &Module) -> String {
    let sdk = module.sdk.as_deref().unwrap_or("");
    match module.system {
        // `Rust 1.85+` is the `rust-version`; `Rust stable` is the channel of a toolchain file.
        System::Cargo => sdk
            .strip_prefix("Rust ")
            .and_then(|v| v.strip_suffix('+'))
            .unwrap_or("")
            .to_string(),
        System::Node => sdk.strip_prefix("Node.js ").unwrap_or(sdk).to_string(),
        _ => sdk.to_string(),
    }
}

/// `group:artifact[:version]`, the version of the field when it gives one.
fn coordinates<'a>(notation: &'a str, version: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    let mut parts = notation.trim().splitn(3, ':');
    let (group, artifact) = (parts.next()?.trim(), parts.next()?.trim());
    let version = match version.trim() {
        "" => parts.next().unwrap_or("").trim(),
        given => given,
    };
    (!group.is_empty() && !artifact.is_empty()).then_some((group, artifact, version))
}

/// The new text of the build file of `module` for a change, or the command that makes it.
pub fn change(module: &Module, root: &Path, text: &str, ask: &Ask) -> Result<Outcome, Refusal> {
    use Refusal::{Unchanged, Unsupported};
    let text_of = |new: Option<String>| new.map(Outcome::Text).ok_or(Unchanged);
    let cargo = |key: &str, value: &str| match cargo_set_package(text, key, value) {
        Ok(new) if new == text => Err(Unchanged),
        Ok(new) => Ok(Outcome::Text(new)),
        Err(CargoError::Inherited) => Err(Refusal::Inherited),
        Err(CargoError::Unreadable) => Err(Unsupported),
    };
    match (module.system, ask) {
        (_, Ask::Level(level) | Ask::Sdk(level)) if level.trim().is_empty() => Err(Unchanged),
        (System::Maven, Ask::Level(level)) => text_of(pom_set_level(text, level)),
        (System::Gradle, Ask::Level(level)) => text_of(gradle_set_level(text, level)),
        (System::Cargo, Ask::Level(edition)) => cargo("edition", edition),
        (System::Cargo, Ask::Sdk(version)) => {
            let version = version
                .trim()
                .trim_start_matches("Rust ")
                .trim_end_matches('+');
            cargo("rust-version", version)
        }
        (System::Node, Ask::Sdk(version)) => text_of(node_set_engines(
            text,
            version.trim().trim_start_matches("Node.js "),
        )),
        (
            System::Maven,
            Ask::Add {
                notation,
                version,
                scope,
            },
        ) => {
            let (group, artifact, version) = coordinates(notation, version).ok_or(Unsupported)?;
            text_of(pom_add_dependency(text, group, artifact, version, scope))
        }
        (
            System::Gradle,
            Ask::Add {
                notation,
                version,
                scope,
            },
        ) => {
            let notation = notation.trim();
            let notation = match coordinates(notation, version) {
                Some((group, artifact, version)) if !notation.starts_with("libs.") => {
                    if version.is_empty() {
                        format!("{group}:{artifact}")
                    } else {
                        format!("{group}:{artifact}:{version}")
                    }
                }
                _ => notation.to_string(),
            };
            let kotlin = module.build_file.extension().is_some_and(|e| e == "kts");
            text_of(gradle_add_dependency(text, scope, &notation, kotlin))
        }
        (
            System::Cargo,
            Ask::Add {
                notation,
                version,
                scope,
            },
        ) => text_of(cargo_add_dependency(text, notation, version, scope)),
        (
            System::Node,
            Ask::Add {
                notation,
                version,
                scope,
            },
        ) => {
            let name = notation.trim();
            if name.is_empty() {
                return Err(Unchanged);
            }
            let package = match version.trim() {
                "" => name.to_string(),
                version => format!("{name}@{version}"),
            };
            let manager = node_manager(&module.dir, root);
            Ok(Outcome::Command(node_command(
                manager,
                &module.dir,
                &package,
                scope == "dev",
                false,
            )))
        }
        (System::Maven, Ask::Remove(library)) => {
            let (group, artifact) = library.name.split_once(':').ok_or(Unsupported)?;
            text_of(pom_remove_dependency(text, group, artifact))
        }
        (System::Gradle, Ask::Remove(library)) => text_of(gradle_remove_dependency(text, library)),
        (System::Cargo, Ask::Remove(library)) => {
            text_of(cargo_remove_dependency(text, &library.name, &library.scope))
        }
        (System::Node, Ask::Remove(library)) => {
            let manager = node_manager(&module.dir, root);
            Ok(Outcome::Command(node_command(
                manager,
                &module.dir,
                &library.name,
                false,
                true,
            )))
        }
        (System::Maven, Ask::Folder { test, rel }) => text_of(pom_set_folder(text, *test, rel)),
        (System::Gradle, Ask::Folder { test, rel }) => text_of(gradle_add_folder(text, *test, rel)),
        _ => Err(Unsupported),
    }
}

#[cfg(test)]
#[path = "../../../test/app/project_structure/edit_tests.rs"]
mod tests;
