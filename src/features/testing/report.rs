//! What the test runners say, as a list of cases: the lines `cargo test` and pytest print as
//! they go, and the reports the others write at the end (the JSON of Jest and Vitest, the XML
//! of JUnit that pytest, Node.js, Bun, Maven and Gradle know).

use super::modules::Module;
use regex::Regex;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, LazyLock},
};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Passed,
    Skipped,
    Failed,
}

/// A test that ran.
#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    /// Where it is in the tree of the results: the file, module or class, the groups, its name.
    pub shown: Vec<String>,
    pub file: Option<PathBuf>,
    /// Its name in the file, as [`super::targets::Target::path`] has it.
    pub path: Vec<String>,
    /// What its runner calls it, to run it again: `editor::tests::moves`, the node of pytest.
    pub id: String,
    pub status: Status,
    pub seconds: Option<f64>,
    /// Why it failed or was skipped, and what it printed.
    pub message: String,
    /// 0-based, when the report tells it.
    pub line: Option<usize>,
}

/// Without the colors and the cursor moves of a terminal.
pub fn plain(text: &str) -> String {
    static ESCAPES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[@-Z\\-_])")
            .expect("escapes")
    });
    ESCAPES.replace_all(text, "").replace('\r', "")
}

/// The paths of a report, as the IDE knows them: from the folder of the run, and through the
/// share of the distribution for a project of WSL.
#[derive(Clone, Debug)]
pub struct Places {
    pub dir: PathBuf,
    pub root: PathBuf,
}

impl Places {
    pub fn path(&self, text: &str) -> PathBuf {
        if text.starts_with('/')
            && let Some(wsl) = crate::wsl::parse(&self.dir)
        {
            return crate::wsl::to_windows(&wsl.distro, text);
        }
        super::modules::normalize(&self.dir.join(text))
    }

    /// A file as the tree names it: from the root of the project, with `/`.
    pub fn label(&self, file: &Path) -> String {
        file.strip_prefix(&self.root)
            .unwrap_or(file)
            .to_string_lossy()
            .replace('\\', "/")
    }
}

/// Two cases of one report with the same name (a name kept as `each %s`) are two rows.
fn distinct(cases: &mut [Case]) {
    let mut seen: HashMap<Vec<String>, usize> = HashMap::new();
    for case in cases {
        let count = seen.entry(case.shown.clone()).or_insert(0);
        *count += 1;
        if *count > 1
            && let Some(last) = case.shown.last_mut()
        {
            last.push_str(&format!(" ({count})"));
        }
    }
}

// ---- Cargo -------------------------------------------------------------------------------

/// Reads the output of `cargo test` line by line.
pub struct Cargo {
    modules: Arc<Vec<Module>>,
    /// The target whose tests are running: the name of its crate.
    krate: String,
    /// The results have a first level with the target: several may run.
    several: bool,
    /// The test whose output is being read, after `failures:`, and that output.
    failure: Option<(String, String)>,
}

/// What a line of the output tells.
#[derive(Debug, PartialEq)]
pub enum Told {
    /// This many more tests will run.
    Total(usize),
    Case(Case),
}

impl Cargo {
    pub fn new(modules: Arc<Vec<Module>>, several: bool) -> Self {
        Self {
            modules,
            krate: String::new(),
            several,
            failure: None,
        }
    }

    pub fn line(&mut self, line: &str) -> Option<Told> {
        static RUNNING: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^\s+Running .*\((?:.*[/\\])?([^/\\]+?)-[0-9a-f]{8,}(?:\.exe)?\)$")
                .expect("running")
        });
        static TEST: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new(r"^test (.+?)(?: - should panic)? \.\.\. (ok|FAILED|ignored)(?:, (.*))?$")
                .expect("test")
        });
        if let Some((name, text)) = &mut self.failure {
            let next = header(line);
            let ended = next.is_some() || line == "failures:" || line.starts_with("test result: ");
            if !ended {
                text.push_str(line);
                text.push('\n');
                return None;
            }
            let (name, text) = (std::mem::take(name), std::mem::take(text));
            self.failure = next.map(|name| (name, String::new()));
            let message = text.trim().to_string();
            return Some(Told::Case(self.case(&name, Status::Failed, message)));
        }
        if let Some(name) = header(line) {
            self.failure = Some((name, String::new()));
            return None;
        }
        if let Some(found) = RUNNING.captures(line) {
            self.krate = found[1].to_string();
            return None;
        }
        if let Some(name) = line.trim_start().strip_prefix("Doc-tests ") {
            self.krate = format!("{name} (doc)");
            return None;
        }
        if let Some(count) = line
            .strip_prefix("running ")
            .and_then(|l| l.strip_suffix(" tests").or_else(|| l.strip_suffix(" test")))
            .and_then(|n| n.parse().ok())
        {
            return Some(Told::Total(count));
        }
        let found = TEST.captures(line)?;
        let status = match &found[2] {
            "ok" => Status::Passed,
            "FAILED" => Status::Failed,
            _ => Status::Skipped,
        };
        let reason = found.get(3).map_or("", |m| m.as_str()).to_string();
        Some(Told::Case(self.case(&found[1], status, reason)))
    }

    /// The case of a test: in the module with the longest path that holds it.
    fn case(&self, name: &str, status: Status, message: String) -> Case {
        let parts: Vec<&str> = name.split("::").collect();
        let module = self
            .modules
            .iter()
            .filter(|m| m.crate_name == self.krate || self.krate.is_empty())
            .filter(|m| {
                m.path.len() < parts.len() && m.path.iter().zip(&parts).all(|(a, b)| a == b)
            })
            .max_by_key(|m| m.path.len());
        let path = parts[module.map_or(0, |m| m.path.len())..]
            .iter()
            .map(|p| p.to_string())
            .collect();
        let mut shown = Vec::new();
        if self.several || parts.len() == 1 {
            shown.push(self.krate.clone());
        }
        if let Some((last, modules)) = parts.split_last() {
            if !modules.is_empty() {
                shown.push(modules.join("::"));
            }
            shown.push(last.to_string());
        }
        Case {
            shown,
            file: module.map(|m| m.file.clone()),
            path,
            id: name.to_string(),
            status,
            seconds: None,
            message,
            line: None,
        }
    }
}

/// `---- editor::tests::moves stdout ----`, before what a failed test printed.
fn header(line: &str) -> Option<String> {
    let name = line
        .strip_prefix("---- ")?
        .strip_suffix(" stdout ----")?
        .trim_end_matches(" - should panic");
    Some(name.to_string())
}

// ---- Jest and Vitest ---------------------------------------------------------------------

/// The JSON report Jest and Vitest share.
pub fn jest(text: &str, places: &Places) -> Result<Vec<Case>, String> {
    let report: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let list = |value: &serde_json::Value| value.as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for result in list(&report["testResults"]) {
        let file = places.path(result["name"].as_str().unwrap_or_default());
        let label = places.label(&file);
        let tests = list(&result["assertionResults"]);
        for test in &tests {
            let mut path: Vec<String> = list(&test["ancestorTitles"])
                .iter()
                .filter_map(|t| t.as_str())
                .filter(|t| !t.is_empty())
                .map(str::to_string)
                .collect();
            path.push(test["title"].as_str().unwrap_or_default().to_string());
            let messages: Vec<String> = list(&test["failureMessages"])
                .iter()
                .filter_map(|m| m.as_str())
                .map(plain)
                .collect();
            let mut shown = vec![label.clone()];
            shown.extend(path.iter().cloned());
            out.push(Case {
                shown,
                file: Some(file.clone()),
                id: path.join(" "),
                path,
                status: match test["status"].as_str() {
                    Some("passed") => Status::Passed,
                    Some("failed") => Status::Failed,
                    _ => Status::Skipped,
                },
                seconds: test["duration"].as_f64().map(|ms| ms / 1000.0),
                message: messages.join("\n\n"),
                line: test["location"]["line"]
                    .as_u64()
                    .map(|l| (l as usize).saturating_sub(1)),
            });
        }
        // A file that could not be read (a syntax error, an import that is not there) has no
        // test: the file itself failed.
        if tests.is_empty() && result["status"] == "failed" {
            out.push(Case {
                shown: vec![label],
                file: Some(file),
                path: Vec::new(),
                id: String::new(),
                status: Status::Failed,
                seconds: None,
                message: plain(result["message"].as_str().unwrap_or_default()),
                line: None,
            });
        }
    }
    distinct(&mut out);
    Ok(out)
}

// ---- JUnit -------------------------------------------------------------------------------

#[derive(Debug, Default)]
struct Element {
    name: String,
    attributes: HashMap<String, String>,
    text: String,
    children: Vec<Element>,
}

impl Element {
    fn get(&self, key: &str) -> &str {
        self.attributes.get(key).map_or("", String::as_str)
    }
}

/// The elements of an XML text, under one without a name.
fn elements(text: &str) -> Result<Element, String> {
    use quick_xml::{Reader, events::Event};
    let open = |start: &quick_xml::events::BytesStart| Element {
        name: start.name().as_ref().to_string(),
        attributes: (start.attributes().flatten())
            .map(|a| (a.key.as_ref().to_string(), entities(&a.value)))
            .collect(),
        ..Element::default()
    };
    let mut reader = Reader::from_str(text);
    let mut stack = vec![Element::default()];
    let close = |stack: &mut Vec<Element>| {
        if stack.len() > 1
            && let Some(element) = stack.pop()
            && let Some(parent) = stack.last_mut()
        {
            parent.children.push(element);
        }
    };
    loop {
        let event = reader.read_event().map_err(|e| e.to_string())?;
        let written = match &event {
            Event::Start(start) => {
                stack.push(open(start));
                continue;
            }
            Event::Empty(start) => {
                stack.push(open(start));
                close(&mut stack);
                continue;
            }
            Event::End(_) => {
                close(&mut stack);
                continue;
            }
            Event::Eof => break,
            Event::Text(text) => text.to_string(),
            Event::CData(text) => text.to_string(),
            // An entity of the text comes apart from it.
            Event::GeneralRef(name) => entities(&format!("&{};", &**name)),
            _ => continue,
        };
        if let Some(element) = stack.last_mut() {
            element.text.push_str(&written);
        }
    }
    // A report cut short (the run was stopped) still gives what it has.
    while stack.len() > 1 {
        close(&mut stack);
    }
    Ok(stack.pop().unwrap_or_default())
}

fn entities(text: &str) -> String {
    quick_xml::escape::unescape(text).map_or_else(|_| text.to_string(), |t| t.into_owned())
}

/// How a runner fills the JUnit format, which leaves the names to each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Flavor {
    Pytest,
    /// Node.js and Bun: a `testsuite` for each `describe`.
    Nested,
    /// Maven and Gradle: the name of the class.
    Java,
    /// CTest: a name for each test, `Suite.Name` for those of GoogleTest.
    Ctest,
    /// A program of GoogleTest (`--gtest_output=xml`): the suite, then the test.
    Gtest,
}

/// The cases of a JUnit report. `only` is the file of the run when there is one, for the
/// reports that do not name it.
pub fn junit(
    text: &str,
    flavor: Flavor,
    places: &Places,
    only: Option<&Path>,
) -> Result<Vec<Case>, String> {
    let document = elements(text)?;
    let mut out = Vec::new();
    suite(&document, flavor, places, only, &mut Vec::new(), &mut out);
    distinct(&mut out);
    Ok(out)
}

fn suite(
    parent: &Element,
    flavor: Flavor,
    places: &Places,
    only: Option<&Path>,
    groups: &mut Vec<String>,
    out: &mut Vec<Case>,
) {
    for element in &parent.children {
        match element.name.as_str() {
            "testsuites" => suite(element, flavor, places, only, groups, out),
            "testsuite" => {
                // Bun wraps the tests of a file in a suite named after it.
                let name = element.get("name");
                let group = flavor == Flavor::Nested && name != element.get("file");
                if group {
                    groups.push(name.to_string());
                }
                suite(element, flavor, places, only, groups, out);
                if group {
                    groups.pop();
                }
            }
            "testcase" => out.push(case(element, flavor, places, only, groups)),
            _ => {}
        }
    }
}

/// Whether the test of an element passed, and what it says about it.
fn outcome(element: &Element) -> (Status, String) {
    let mut status = Status::Passed;
    let mut parts: Vec<String> = Vec::new();
    for child in &element.children {
        let text = child.text.trim();
        match child.name.as_str() {
            "failure" | "error" => {
                status = Status::Failed;
                // The stack often starts with the message.
                let short = child.get("message").trim();
                let known = short.lines().next().is_none_or(|l| text.contains(l));
                parts.push(if known {
                    text.to_string()
                } else {
                    format!("{short}\n{text}")
                });
            }
            "skipped" => {
                status = Status::Skipped;
                // Node.js writes `true` for a test skipped without a reason.
                let reason = child.get("message");
                if reason != "true" {
                    parts.push(reason.to_string());
                }
            }
            "system-out" | "system-err" => parts.push(text.to_string()),
            _ => {}
        }
    }
    parts.retain(|p| !p.is_empty());
    (status, plain(parts.join("\n\n").trim()))
}

fn case(
    element: &Element,
    flavor: Flavor,
    places: &Places,
    only: Option<&Path>,
    groups: &[String],
) -> Case {
    let name = element.get("name").to_string();
    let (status, message) = outcome(element);
    let file = Some(element.get("file"))
        .filter(|f| !f.is_empty())
        .map(|f| places.path(f))
        .or_else(|| only.map(Path::to_path_buf));
    let label = file.as_deref().map(|f| places.label(f));
    let mut line: Option<usize> = element.get("line").parse().ok();
    let class = element.get("classname");
    let (mut shown, path, id);
    match flavor {
        Flavor::Nested => {
            let mut names = groups.to_vec();
            names.push(name);
            id = names.join(" ");
            // Bun counts from 1.
            line = line.map(|l| l.saturating_sub(1));
            shown = Vec::from_iter(label);
            shown.extend(names.iter().cloned());
            path = names;
        }
        Flavor::Pytest => {
            let relative = element.get("file").replace('\\', "/");
            let module = relative.trim_end_matches(".py").replace('/', ".");
            let mut names: Vec<String> = class
                .strip_prefix(&module)
                .unwrap_or(class)
                .split('.')
                .filter(|p| !p.is_empty())
                .map(str::to_string)
                .collect();
            names.push(name);
            id = format!("{relative}::{}", names.join("::"));
            shown = Vec::from_iter(label);
            shown.extend(names.iter().cloned());
            path = names;
        }
        Flavor::Java => {
            // `com.acme.OuterTest$Inner`: the package, then the classes of the file.
            let simple = class.rsplit('.').next().unwrap_or(class);
            let mut names: Vec<String> = simple.split('$').map(str::to_string).collect();
            // Gradle writes `adds()`, as JUnit 5 names it.
            let name = name.strip_suffix("()").unwrap_or(&name).to_string();
            id = format!("{class}.{name}");
            shown = vec![class.to_string(), name.clone()];
            names.push(name);
            path = names;
        }
        Flavor::Ctest => {
            // `Suite.Name`, as `gtest_discover_tests` names the tests of GoogleTest.
            let names: Vec<String> = match name.split_once('.') {
                Some((suite, test)) if !suite.contains('/') && !test.contains(['/', '.']) => {
                    vec![suite.to_string(), test.to_string()]
                }
                _ => vec![name.clone()],
            };
            id = name;
            shown = names.clone();
            path = names;
        }
        Flavor::Gtest => {
            // GoogleTest counts from 1.
            line = line.map(|l| l.saturating_sub(1));
            id = format!("{class}.{name}");
            shown = vec![class.to_string(), name.clone()];
            path = vec![class.to_string(), name];
        }
    }
    Case {
        shown,
        file,
        path,
        id,
        status,
        seconds: element.get("time").replace(',', "").parse().ok(),
        message,
        line,
    }
}

// ---- .NET --------------------------------------------------------------------------------

/// `00:00:01.2500000` in seconds.
fn trx_seconds(duration: &str) -> Option<f64> {
    let mut parts = duration.split(':').rev();
    let seconds: f64 = parts.next()?.parse().ok()?;
    let minutes: f64 = parts.next().map_or(Ok(0.0), str::parse).ok()?;
    let hours: f64 = parts.next().map_or(Ok(0.0), str::parse).ok()?;
    Some(hours * 3600.0 + minutes * 60.0 + seconds)
}

/// The tests of a report (`id` → class and method) and its results.
fn trx_walk<'a>(
    parent: &'a Element,
    tests: &mut HashMap<String, (String, String)>,
    results: &mut Vec<&'a Element>,
) {
    for element in &parent.children {
        match element.name.as_str() {
            "UnitTest" => {
                if let Some(method) = element.children.iter().find(|m| m.name == "TestMethod") {
                    // MSTest may add the assembly after a comma.
                    let class = method.get("className").split(',').next().unwrap_or("");
                    tests.insert(
                        element.get("id").to_string(),
                        (class.trim().to_string(), method.get("name").to_string()),
                    );
                }
            }
            "UnitTestResult" => results.push(element),
            _ => trx_walk(element, tests, results),
        }
    }
}

/// The text of the first element named `name` under `parent`, at any depth.
fn trx_text<'a>(parent: &'a Element, name: &str) -> Option<&'a str> {
    parent.children.iter().find_map(|c| {
        if c.name == name {
            Some(c.text.trim())
        } else {
            trx_text(c, name)
        }
    })
}

/// The cases of the report of `dotnet test` (`--logger trx`). The files of the classes are found
/// afterwards (`command::csharp_source`).
pub fn trx(text: &str) -> Result<Vec<Case>, String> {
    let document = elements(text.trim_start_matches('\u{feff}'))?;
    let mut tests = HashMap::new();
    let mut results = Vec::new();
    trx_walk(&document, &mut tests, &mut results);
    let mut out = Vec::new();
    for result in results {
        let (class, method) = tests.get(result.get("testId")).cloned().unwrap_or_default();
        let test_name = result.get("testName");
        // xUnit names a test in full (`Acme.CalcTests.Adds(a: 1)`), NUnit and MSTest by its method.
        let shown_name = test_name
            .strip_prefix(&format!("{class}."))
            .unwrap_or(test_name)
            .to_string();
        let method = match method.is_empty() {
            true => shown_name.split('(').next().unwrap_or("").to_string(),
            false => method,
        };
        let simple = class.rsplit('.').next().unwrap_or(&class);
        let mut path: Vec<String> = simple
            .split('+')
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect();
        path.push(shown_name.clone());
        let status = match result.get("outcome") {
            "Passed" => Status::Passed,
            "Failed" | "Error" | "Timeout" | "Aborted" => Status::Failed,
            _ => Status::Skipped,
        };
        let parts: Vec<&str> = ["Message", "StackTrace", "StdOut"]
            .iter()
            .filter_map(|n| trx_text(result, n))
            .filter(|t| !t.is_empty())
            .collect();
        out.push(Case {
            shown: vec![class.clone(), shown_name],
            file: None,
            path,
            id: format!("{class}.{method}"),
            status,
            seconds: trx_seconds(result.get("duration")),
            message: plain(&parts.join("\n\n")),
            line: None,
        });
    }
    distinct(&mut out);
    Ok(out)
}

// ---- pytest ------------------------------------------------------------------------------

/// A line of `pytest -v`: the tests show as they end, before the report.
pub fn pytest_line(line: &str, places: &Places) -> Option<Case> {
    static RESULT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(\S.*?\.py)::(.+?) (PASSED|FAILED|ERROR|SKIPPED|XFAIL|XPASS)\b")
            .expect("pytest")
    });
    let found = RESULT.captures(line)?;
    // `test_small[a::b]`: what is between brackets is not a name.
    let at = found[2].find('[').unwrap_or(found[2].len());
    let (names, parameters) = found[2].split_at(at);
    let mut path: Vec<String> = names.split("::").map(str::to_string).collect();
    if let Some(last) = path.last_mut() {
        last.push_str(parameters);
    }
    let file = places.path(&found[1]);
    let mut shown = vec![places.label(&file)];
    shown.extend(path.iter().cloned());
    Some(Case {
        shown,
        file: Some(file),
        id: format!("{}::{}", &found[1], path.join("::")),
        path,
        status: match &found[3] {
            "PASSED" | "XPASS" => Status::Passed,
            "FAILED" | "ERROR" => Status::Failed,
            _ => Status::Skipped,
        },
        seconds: None,
        message: String::new(),
        line: None,
    })
}

// ---- go test -----------------------------------------------------------------------------

/// Reads the events of `go test -json` line by line: the tests as they end, and the output
/// to show in place of the JSON.
pub struct GoTest {
    module: PathBuf,
    /// The path of the module, as the packages start with it.
    path: String,
    /// What each running test printed, by package and name.
    output: HashMap<(String, String), String>,
    /// Where the functions of the tests of a package are: name, file, 0-based line.
    places: HashMap<String, Vec<(String, PathBuf, usize)>>,
}

/// What a line of `go test -json` tells.
#[derive(Debug, Default, PartialEq)]
pub struct GoLine {
    /// The text to show; none for an event without output.
    pub shown: Option<String>,
    pub case: Option<Case>,
}

impl GoTest {
    pub fn new(module: PathBuf, path: String) -> Self {
        Self {
            module,
            path,
            output: HashMap::new(),
            places: HashMap::new(),
        }
    }

    /// The folder of a package of the module: `example.com/app/store` is `<module>/store`.
    pub fn package_dir(&self, package: &str) -> PathBuf {
        let rest = match package.strip_prefix(&self.path) {
            Some(rest) if !self.path.is_empty() => rest.trim_start_matches('/'),
            _ => "",
        };
        rest.split('/')
            .filter(|p| !p.is_empty())
            .fold(self.module.clone(), |dir, part| dir.join(part))
    }

    /// The file and the line of the function of a test, read from the `_test.go` files of its
    /// package.
    fn place(&mut self, package: &str, name: &str) -> Option<(PathBuf, usize)> {
        let dir = self.package_dir(package);
        let found = self.places.entry(package.to_string()).or_insert_with(|| {
            let mut out = Vec::new();
            let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.to_string_lossy().ends_with("_test.go"))
                .collect();
            files.sort();
            for file in files {
                let Ok(text) = std::fs::read_to_string(&file) else {
                    continue;
                };
                for (line, content) in text.lines().enumerate() {
                    if let Some(rest) = content.strip_prefix("func ") {
                        let name: String = rest
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        if !name.is_empty() {
                            out.push((name, file.clone(), line));
                        }
                    }
                }
            }
            out
        });
        found
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, file, line)| (file.clone(), *line))
    }

    pub fn line(&mut self, line: &str) -> GoLine {
        let Ok(event) = serde_json::from_str::<serde_json::Value>(line) else {
            // What is not an event (an error of the build) is shown as it is.
            return GoLine {
                shown: Some(line.to_string()),
                case: None,
            };
        };
        let text = |key: &str| event[key].as_str().unwrap_or_default().to_string();
        let (action, package, test) = (text("Action"), text("Package"), text("Test"));
        let output = text("Output");
        let shown = (!output.is_empty()).then(|| output.trim_end_matches('\n').to_string());
        if test.is_empty() {
            return GoLine { shown, case: None };
        }
        let key = (package.clone(), test.clone());
        let status = match action.as_str() {
            "output" => {
                // The `=== RUN` lines are the runner's, not the test's.
                let own = !output.starts_with("=== ") && !output.trim_start().starts_with("--- ");
                if own {
                    self.output.entry(key).or_default().push_str(&output);
                }
                return GoLine { shown, case: None };
            }
            "pass" => Status::Passed,
            "fail" => Status::Failed,
            "skip" => Status::Skipped,
            _ => return GoLine { shown, case: None },
        };
        let message = self.output.remove(&key).unwrap_or_default();
        let path: Vec<String> = test.split('/').map(str::to_string).collect();
        let place = self.place(&package, &path[0]);
        let label = match package.strip_prefix(&self.path) {
            Some("") if !self.path.is_empty() => {
                package.rsplit('/').next().unwrap_or("").to_string()
            }
            Some(rest) if !self.path.is_empty() => rest.trim_start_matches('/').to_string(),
            _ => package.clone(),
        };
        let mut shown_path = vec![label];
        shown_path.extend(path.iter().cloned());
        GoLine {
            shown,
            case: Some(Case {
                shown: shown_path,
                file: place.as_ref().map(|(file, _)| file.clone()),
                line: place.map(|(_, line)| line).filter(|_| path.len() == 1),
                path,
                id: test,
                status,
                seconds: event["Elapsed"].as_f64(),
                message: message.trim().to_string(),
            }),
        }
    }
}

// ---- The names of the source -------------------------------------------------------------

/// Whether a name of the results is the one of the source: the same, or the one the runner
/// made from it (`each %s` gives `each 1`, `test_small` gives `test_small[1]`).
pub fn same_name(source: &str, shown: &str, many: bool) -> bool {
    if source == shown {
        return true;
    }
    if let Some(rest) = shown.strip_prefix(source)
        && (rest.starts_with('[') || rest.starts_with('('))
    {
        return true;
    }
    many && Regex::new(&format!("^(?s:{})$", title_pattern(source)))
        .is_ok_and(|r| r.is_match(shown))
}

/// A title of Jest or Vitest as a regular expression: what it takes from a table or from a
/// variable (`%s`, `$name`, `${n}`) matches anything.
pub fn title_pattern(title: &str) -> String {
    static HOLES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"%[sdifjop#$%]|\$\{[^}]*\}|\$[A-Za-z_#][\w.]*").expect("holes")
    });
    let mut out = String::new();
    let mut last = 0;
    for hole in HOLES.find_iter(title) {
        out.push_str(&regex::escape(&title[last..hole.start()]));
        out.push_str(".*");
        last = hole.end();
    }
    out.push_str(&regex::escape(&title[last..]));
    out
}

/// Whether a case is the test at `path` of the file, or is in the group there.
pub fn belongs(case: &[String], path: &[String], many: bool) -> bool {
    case.len() >= path.len()
        && path
            .iter()
            .zip(case)
            .all(|(source, shown)| same_name(source, shown, many))
}

#[cfg(test)]
#[path = "../../../test/features/testing/report_tests.rs"]
mod tests;
