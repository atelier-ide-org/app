//! Reading coverage reports: LCOV (with the reader of the quality tools of the MCP server),
//! Cobertura (coverage.py, pytest-cov, coverlet, gcovr), JaCoCo (Maven, Gradle) and the cover
//! profiles of Go, all into the per-file line hits of [`Coverage`].

use crate::plugins::builtins::mcp::quality::lcov::{Coverage, FileCov};
use quick_xml::{Reader, events::Event};
use std::path::{Path, PathBuf};

/// The kind of a report file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Lcov,
    Cobertura,
    Jacoco,
    /// The cover profile of Go (`go test -coverprofile`, `go tool covdata textfmt`).
    GoCover,
}

impl Format {
    /// The kind of a report, by its name, then by its first lines.
    pub fn of(path: &Path, text: &str) -> Option<Format> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if name.ends_with(".info") || name.ends_with(".lcov") {
            return Some(Format::Lcov);
        }
        if text.trim_start_matches('\u{feff}').starts_with("mode:") {
            return Some(Format::GoCover);
        }
        let head: String = text.chars().take(2000).collect();
        if head.contains("<report") && (head.contains("jacoco") || head.contains("JACOCO")) {
            Some(Format::Jacoco)
        } else if head.contains("<coverage") {
            Some(Format::Cobertura)
        } else if head.lines().any(|l| l.starts_with("SF:")) {
            Some(Format::Lcov)
        } else {
            None
        }
    }
}

/// Reads a report. `base` is the folder its relative paths start from: the folder the runner ran
/// in for LCOV and Cobertura, the module (with its `src` folder) for JaCoCo.
pub fn read(text: &str, format: Format, base: &Path) -> Coverage {
    match format {
        Format::Lcov => Coverage::parse(text, base),
        Format::Cobertura => {
            let mut cov = Coverage::default();
            for (path, file) in cobertura(text, base) {
                cov.insert(path, file);
            }
            cov
        }
        Format::Jacoco => {
            let mut cov = Coverage::default();
            for (path, file) in jacoco(text, |rel| java_source(base, rel)) {
                cov.insert(path, file);
            }
            cov
        }
        Format::GoCover => {
            let mut cov = Coverage::default();
            let module = go_module(base).unwrap_or_else(|| base.to_path_buf());
            let path = std::fs::read_to_string(module.join("go.mod"))
                .ok()
                .and_then(|t| crate::languages::go::module_path(&t).map(str::to_string))
                .unwrap_or_default();
            for (path, file) in go_cover(text, base, &module, &path) {
                cov.insert(path, file);
            }
            cov
        }
    }
}

/// The folder of the Go module of `dir`: the nearest one above it with a `go.mod`.
pub fn go_module(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|d| d.join("go.mod").is_file())
        .map(Path::to_path_buf)
}

/// The files of a cover profile of Go: after its `mode:` line, one block of statements a line,
/// `example.com/app/pkg/a.go:12.34,14.2 3 1` (its start line and column, its end, its number of
/// statements and how many times it ran). A file is named by its import path, under the path
/// `module_path` of the module in `module`; `command-line-arguments/a.go` (a `go run a.go`) is in
/// `dir`. A line takes the most a block on it ran; a line two blocks or more share (an `if`, an
/// `else`) has a branch for each of them.
pub fn go_cover(
    text: &str,
    dir: &Path,
    module: &Path,
    module_path: &str,
) -> Vec<(PathBuf, FileCov)> {
    use std::collections::BTreeMap;
    // The same block is listed by each package that ran it.
    let mut blocks: BTreeMap<(String, usize, usize, String), u64> = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim().trim_start_matches('\u{feff}');
        if line.is_empty() || line.starts_with("mode:") {
            continue;
        }
        let Some((name, numbers)) = line.rsplit_once(':') else {
            continue;
        };
        let mut parts = numbers.split_whitespace();
        let (Some(range), Some(_), Some(count)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        let Some((start, end)) = range.split_once(',') else {
            continue;
        };
        let line_of = |p: &str| p.split('.').next().and_then(|l| l.parse::<usize>().ok());
        let (Some(first), Some(last), Ok(count)) =
            (line_of(start), line_of(end), count.parse::<u64>())
        else {
            continue;
        };
        *blocks
            .entry((name.to_string(), first, last.max(first), range.to_string()))
            .or_insert(0) += count;
    }
    let mut files: BTreeMap<String, BTreeMap<usize, Vec<u64>>> = BTreeMap::new();
    for ((name, first, last, _), count) in blocks {
        let lines = files.entry(name).or_default();
        for line in first..=last {
            lines.entry(line).or_default().push(count);
        }
    }
    let mut out = Vec::new();
    for (name, lines) in files {
        let Some(path) = go_file(&name, dir, module, module_path) else {
            continue;
        };
        let mut file = FileCov::default();
        for (line, counts) in lines {
            file.lines
                .insert(line, counts.iter().copied().max().unwrap_or(0));
            if counts.len() > 1 {
                file.branches.extend(counts.iter().map(|c| (line, *c > 0)));
            }
        }
        out.push((path, file));
    }
    out
}

/// The file of a name of a cover profile of Go, when it is one of the module (or a path).
fn go_file(name: &str, dir: &Path, module: &Path, module_path: &str) -> Option<PathBuf> {
    let under = |prefix: &str| {
        (!prefix.is_empty())
            .then(|| name.strip_prefix(prefix)?.strip_prefix('/'))
            .flatten()
    };
    if let Some(rel) = under(module_path) {
        return Some(module.join(rel));
    }
    if let Some(rel) = under("command-line-arguments") {
        return Some(dir.join(rel));
    }
    let path = Path::new(name);
    if path.is_absolute() || name.get(1..3) == Some(":/") {
        return Some(path.to_path_buf());
    }
    // A package of another module (with `-coverpkg`) is not in the project.
    let path = module.join(name);
    path.is_file().then_some(path)
}

fn attribute(start: &quick_xml::events::BytesStart, name: &str) -> Option<String> {
    start
        .attributes()
        .flatten()
        .find(|a| a.key.as_ref() == name)
        .map(|a| {
            let raw = a.value.to_string();
            quick_xml::escape::unescape(&raw).map_or(raw.clone(), |t| t.into_owned())
        })
}

/// `50% (1/2)`: the branches taken and their number.
fn condition(text: &str) -> Option<(usize, usize)> {
    let inside = text.split_once('(')?.1.split_once(')')?.0;
    let (taken, total) = inside.split_once('/')?;
    Some((taken.trim().parse().ok()?, total.trim().parse().ok()?))
}

fn branches(file: &mut FileCov, line: usize, taken: usize, total: usize) {
    for i in 0..total {
        file.branches.push((line, i < taken));
    }
}

/// The files of a Cobertura report: their lines and branches. The names of the files are
/// relative to the first `<source>` of the report (made absolute from `base`).
pub fn cobertura(text: &str, base: &Path) -> Vec<(PathBuf, FileCov)> {
    let mut reader = Reader::from_str(text);
    let mut sources: Vec<String> = Vec::new();
    let mut in_source = false;
    let mut files: Vec<(String, FileCov)> = Vec::new();
    // The lines of a `<method>` repeat those of its class.
    let mut in_method = 0usize;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(start) => match start.name().as_ref() {
                "source" => in_source = true,
                "class" => {
                    let name = attribute(&start, "filename").unwrap_or_default();
                    files.push((name, FileCov::default()));
                }
                "method" => in_method += 1,
                "line" if in_method == 0 => cobertura_line(&start, &mut files),
                _ => {}
            },
            Event::Empty(start) if start.name().as_ref() == "line" && in_method == 0 => {
                cobertura_line(&start, &mut files);
            }
            Event::Text(t) if in_source => {
                let source = t.trim().to_string();
                if !source.is_empty() {
                    sources.push(source);
                }
            }
            Event::End(end) => match end.name().as_ref() {
                "source" => in_source = false,
                "method" => in_method = in_method.saturating_sub(1),
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    let source = sources
        .iter()
        .map(|s| base.join(s))
        .find(|p| p.is_dir())
        .or_else(|| sources.first().map(|s| base.join(s)))
        .unwrap_or_else(|| base.to_path_buf());
    // A class of Cobertura is a file for Python; several classes of a file (Java) are merged.
    let mut out: Vec<(PathBuf, FileCov)> = Vec::new();
    for (name, file) in files {
        // coverlet lists several sources when the projects are in different folders: the file
        // is under one of them.
        let path = match sources.len() > 1 {
            true => sources
                .iter()
                .map(|s| base.join(s).join(&name))
                .find(|p| p.is_file())
                .unwrap_or_else(|| source.join(&name)),
            false => source.join(&name),
        };
        match out.iter_mut().find(|(p, _)| *p == path) {
            Some((_, known)) => {
                for (line, hits) in file.lines {
                    *known.lines.entry(line).or_insert(0) += hits;
                }
                known.branches.extend(file.branches);
            }
            None => out.push((path, file)),
        }
    }
    out
}

fn cobertura_line(start: &quick_xml::events::BytesStart, files: &mut [(String, FileCov)]) {
    let Some((_, file)) = files.last_mut() else {
        return;
    };
    let Some(line) = attribute(start, "number").and_then(|n| n.parse::<usize>().ok()) else {
        return;
    };
    let hits = attribute(start, "hits")
        .and_then(|h| h.parse::<u64>().ok())
        .unwrap_or(0);
    *file.lines.entry(line).or_insert(0) += hits;
    // coverlet writes `True`.
    if attribute(start, "branch").is_some_and(|b| b.eq_ignore_ascii_case("true"))
        && let Some((taken, total)) = attribute(start, "condition-coverage")
            .as_deref()
            .and_then(condition)
    {
        branches(file, line, taken, total);
    }
}

/// The files of a JaCoCo report: `<package name="com/acme">` holds `<sourcefile name="A.java">`
/// whose `<line nr mi ci mb cb>` say the instructions and branches missed and covered. `resolve`
/// finds the file of `com/acme/A.java`.
pub fn jacoco(text: &str, resolve: impl Fn(&str) -> PathBuf) -> Vec<(PathBuf, FileCov)> {
    let mut reader = Reader::from_str(text);
    let mut package = String::new();
    let mut out: Vec<(PathBuf, FileCov)> = Vec::new();
    let mut current: Option<(String, FileCov)> = None;
    while let Ok(event) = reader.read_event() {
        match event {
            Event::Start(start) => match start.name().as_ref() {
                "package" => package = attribute(&start, "name").unwrap_or_default(),
                "sourcefile" => {
                    let name = attribute(&start, "name").unwrap_or_default();
                    let rel = match package.is_empty() {
                        true => name,
                        false => format!("{package}/{name}"),
                    };
                    current = Some((rel, FileCov::default()));
                }
                _ => {}
            },
            Event::Empty(start) if start.name().as_ref() == "line" => {
                if let Some((_, file)) = &mut current {
                    let number = |key| {
                        attribute(&start, key)
                            .and_then(|v| v.parse::<u64>().ok())
                            .unwrap_or(0)
                    };
                    let Some(line) = attribute(&start, "nr").and_then(|n| n.parse().ok()) else {
                        continue;
                    };
                    file.lines.insert(line, number("ci"));
                    let (missed, covered) = (number("mb") as usize, number("cb") as usize);
                    branches(file, line, covered, missed + covered);
                }
            }
            Event::End(end) => match end.name().as_ref() {
                "sourcefile" => {
                    if let Some((rel, file)) = current.take() {
                        out.push((resolve(&rel), file));
                    }
                }
                "package" => package.clear(),
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }
    out
}

/// The folders of a Maven or Gradle module that hold sources.
const SOURCE_ROOTS: &[&str] = &[
    "src/main/java",
    "src/main/kotlin",
    "src/test/java",
    "src/test/kotlin",
    "src",
];

/// The file of `com/acme/A.java` in a module, else where it would be in `src/main/java`. A
/// Kotlin file may leave out the first folders of its package (`com/acme/util/B.kt` in
/// `src/main/kotlin/util/B.kt`), as the conventions of Kotlin advise.
pub fn java_source(module: &Path, rel: &str) -> PathBuf {
    let parts: Vec<&str> = rel.split('/').collect();
    (0..parts.len())
        .flat_map(|skip| {
            let rel = parts[skip..].join("/");
            SOURCE_ROOTS
                .iter()
                .map(move |root| module.join(root).join(&rel))
        })
        .find(|p| p.is_file())
        .unwrap_or_else(|| module.join(SOURCE_ROOTS[0]).join(rel))
}

/// The module a JaCoCo report was written for: the nearest folder above it with a build file
/// (`target/site/jacoco/jacoco.xml`, `build/reports/jacoco/test/jacocoTestReport.xml`).
pub fn module_of(report: &Path) -> PathBuf {
    const BUILDS: &[&str] = &["pom.xml", "build.gradle", "build.gradle.kts"];
    report
        .ancestors()
        .skip(1)
        .take(6)
        .find(|d| BUILDS.iter().any(|b| d.join(b).is_file()))
        .unwrap_or_else(|| report.parent().unwrap_or(report))
        .to_path_buf()
}

#[cfg(test)]
#[path = "../../../test/features/coverage/parse_tests.rs"]
mod tests;
