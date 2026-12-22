//! The command that runs tests: which runner a file has, and how to ask it for one test, a
//! group, a file or the whole project.

use super::{
    modules::{self, Module},
    report::{Flavor, Places, title_pattern},
    targets::java_package,
};
use crate::plugins::builtins::{cargo, gradle, maven, runtimes};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

/// A test, a group (`suite`), or a whole file when `path` is empty.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pick {
    pub file: PathBuf,
    pub path: Vec<String>,
    pub suite: bool,
    pub many: bool,
    /// What the runner called it, for a test of the last results.
    pub id: Option<String>,
}

/// What the user asked to run. No pick: all the tests of the project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub root: PathBuf,
    /// The active file: the project may have several runners.
    pub near: Option<PathBuf>,
    pub picks: Vec<Pick>,
    pub title: String,
    /// Run with Coverage: the runner measures which lines ran (see `features::coverage`).
    pub coverage: bool,
}

/// How the output is read while it comes.
#[derive(Clone, Debug)]
pub enum Live {
    None,
    Cargo {
        modules: Arc<Vec<Module>>,
        several: bool,
    },
    Pytest,
    /// The events of `go test -json`, from the folder of the module.
    GoTest {
        module: PathBuf,
        /// The path the `go.mod` declares (`example.com/app`).
        path: String,
    },
}

/// What is read once the runner ended.
#[derive(Clone, Debug)]
pub enum Report {
    None,
    Jest(PathBuf),
    Junit(PathBuf, Flavor),
    /// The folders where Maven and Gradle write a report for each class.
    Folders(Vec<PathBuf>),
    /// The report of `dotnet test` (`.trx`).
    Trx(PathBuf),
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub program: String,
    pub args: Vec<String>,
    pub env: Vec<(String, std::ffi::OsString)>,
    pub live: Live,
    pub report: Report,
    /// The folder of the run is `places.dir`.
    pub places: Places,
    /// The one file of the run.
    pub only: Option<PathBuf>,
    /// The coverage report the run writes, when run with coverage.
    pub coverage: Option<crate::features::coverage::Spec>,
    /// What runs first in the same folder, each once the one before went well: the build of a
    /// project of C or C++.
    pub before: Vec<(String, Vec<String>)>,
}

impl Plan {
    fn new(program: impl Into<String>, args: Vec<String>, dir: &Path, root: &Path) -> Self {
        Self {
            program: program.into(),
            args,
            env: Vec::new(),
            live: Live::None,
            report: Report::None,
            places: Places {
                dir: dir.to_path_buf(),
                root: root.to_path_buf(),
            },
            only: None,
            coverage: None,
            before: Vec::new(),
        }
    }

    /// The command as it would be typed, for the first line of the output.
    pub fn shown(&self) -> String {
        std::iter::once(&self.program)
            .chain(&self.args)
            .map(|a| {
                if a.is_empty() || a.contains([' ', '"', '|', '(', '&']) {
                    format!("\"{}\"", a.replace('"', "\\\""))
                } else {
                    a.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

/// `path` and the folders above it, up to the root of the project.
fn up<'a>(path: &'a Path, root: &'a Path) -> impl Iterator<Item = &'a Path> {
    path.ancestors().take_while(move |d| d.starts_with(root))
}

fn has(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|n| dir.join(n).is_file())
}

const MAVEN: &[&str] = &["pom.xml"];
const GRADLE: &[&str] = &[
    "build.gradle",
    "build.gradle.kts",
    "settings.gradle",
    "settings.gradle.kts",
];
const GRADLE_ROOT: &[&str] = &["settings.gradle", "settings.gradle.kts"];
const PYTEST: &[&str] = &[
    "pytest.ini",
    "pyproject.toml",
    "tox.ini",
    "setup.cfg",
    "setup.py",
    "conftest.py",
];

/// Makes the command. It reads the files of the project: never on the thread of the interface.
pub fn plan(request: &Request) -> Result<Plan, String> {
    let mut plan = match request.picks.first() {
        Some(pick) => for_file(request, &pick.file)?,
        None => whole_project(request)?,
    };
    // A project of WSL keeps the environment of its distribution.
    if crate::wsl::parse(&request.root).is_none() {
        plan.env = runtimes::install::environment(&request.root);
    }
    plan.only = request
        .picks
        .first()
        .map(|p| p.file.clone())
        .filter(|file| request.picks.iter().all(|p| p.file == *file));
    if request.coverage {
        plan.coverage = Some(crate::features::coverage::wrap::test_plan(
            &mut plan,
            &request.root,
        )?);
    }
    Ok(plan)
}

fn for_file(request: &Request, file: &Path) -> Result<Plan, String> {
    let extension = file
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "rs" => rust(request, file),
        "js" | "jsx" | "mjs" | "cjs" | "ts" | "tsx" | "mts" | "cts" => javascript(request, file),
        "py" => python(request, Some(file)),
        "java" | "kt" | "kts" => java(request, file),
        "go" => go(request, file),
        "cs" | "csproj" => dotnet(request, Some(file)),
        "c" | "h" | "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => cpp(request, file),
        _ => Err(tr!("testing.no_runner").into()),
    }
}

/// The tests of the project, with the runner of the active file if it has one, else the first
/// one the project has.
fn whole_project(request: &Request) -> Result<Plan, String> {
    let root = &request.root;
    if let Some(near) = &request.near
        && let Ok(plan) = for_file(request, near)
    {
        return Ok(plan);
    }
    if has(root, &["Cargo.toml"]) {
        rust(request, &root.join("Cargo.toml"))
    } else if has(root, MAVEN) || has(root, GRADLE) {
        java(request, &root.join("pom.xml"))
    } else if has(root, &["go.mod"]) {
        go(request, &root.join("go.mod"))
    } else if has(root, &["package.json"]) {
        javascript(request, &root.join("package.json"))
    } else if has(root, PYTEST) {
        python(request, None)
    } else if crate::languages::csharp::server_solution(root).is_some()
        || !crate::languages::csharp::projects(root).is_empty()
    {
        dotnet(request, None)
    } else if crate::languages::cpp::build::enables_testing(root, &root.join("CMakeLists.txt")) {
        cpp(request, &root.join("CMakeLists.txt"))
    } else if root.join("tests").is_dir() {
        python(request, None)
    } else {
        Err(tr!("testing.no_runner").into())
    }
}

/// A file for the report of a run, in the temporary folder: its name for the runner and the
/// one for the IDE, which differ for a project of WSL.
pub fn report_file(root: &Path, extension: &str) -> (String, PathBuf) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let name = format!(
        "atelier-tests-{}-{}.{extension}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    match crate::wsl::parse(root) {
        Some(wsl) => {
            let linux = format!("/tmp/{name}");
            let windows = crate::wsl::to_windows(&wsl.distro, &linux);
            (linux, windows)
        }
        None => {
            let path = std::env::temp_dir().join(name);
            (path.to_string_lossy().into_owned(), path)
        }
    }
}

/// A path for the runner, from the folder it runs in, with `/`.
fn relative(path: &Path, dir: &Path) -> String {
    let path = path.strip_prefix(dir).unwrap_or(path);
    path.to_string_lossy().replace('\\', "/")
}

/// A file of the project as the runner names it in full.
fn absolute(path: &Path) -> String {
    match crate::wsl::parse(path) {
        Some(wsl) => wsl.linux,
        None => path.to_string_lossy().into_owned(),
    }
}

// ---- Rust --------------------------------------------------------------------------------

fn rust(request: &Request, file: &Path) -> Result<Plan, String> {
    let root = &request.root;
    let no_cargo = || tr!("testing.no_cargo").to_string();
    if request.picks.is_empty() {
        let dir = if has(root, &["Cargo.toml"]) {
            root.as_path()
        } else {
            up(file, root)
                .find(|d| has(d, &["Cargo.toml"]))
                .ok_or_else(no_cargo)?
        };
        let mut packages = cargo::scan(root);
        packages.retain(|p| p.dir.starts_with(dir));
        let mut plan = Plan::new(
            "cargo",
            words(&["test", "--color", "never", "--workspace", "--no-fail-fast"]),
            dir,
            root,
        );
        plan.live = Live::Cargo {
            modules: Arc::new(packages.iter().flat_map(modules::of_package).collect()),
            several: true,
        };
        return Ok(plan);
    }
    // The packages of the files: more than one only for the failures of a whole workspace.
    let mut packages: Vec<cargo::Package> = Vec::new();
    for pick in &request.picks {
        let dir = up(&pick.file, root)
            .find(|d| has(d, &["Cargo.toml"]))
            .ok_or_else(no_cargo)?;
        if !packages.iter().any(|p| p.dir == dir) {
            packages.push(cargo::read_package(dir, root).ok_or_else(no_cargo)?);
        }
    }
    let dir = packages[0].dir.clone();
    let found: Vec<Module> = packages.iter().flat_map(modules::of_package).collect();
    let mut names = Vec::new();
    let mut targets: Vec<Vec<String>> = Vec::new();
    let mut exact = true;
    for pick in &request.picks {
        let module = found.iter().find(|m| m.file == pick.file);
        if let Some(module) = module
            && !targets.contains(&module.target)
        {
            targets.push(module.target.clone());
        }
        if let Some(id) = &pick.id {
            names.push(id.clone());
            continue;
        }
        let module = module
            .ok_or_else(|| trf!("testing.not_a_module", file = relative(&pick.file, root)))?;
        let parts: Vec<&str> = (module.path.iter().chain(&pick.path))
            .map(String::as_str)
            .collect();
        let mut name = parts.join("::");
        if pick.suite || pick.many || pick.path.is_empty() {
            exact = false;
            if !name.is_empty() {
                name.push_str("::");
            }
        }
        if !name.is_empty() {
            names.push(name);
        }
    }
    let mut args = words(&["test", "--color", "never"]);
    let several = targets.len() != 1 || packages.len() > 1;
    if several {
        if packages.len() > 1 {
            for package in &packages {
                args.extend(["-p".into(), package.name.clone()]);
            }
        }
        args.push("--no-fail-fast".into());
    } else {
        args.extend(targets.remove(0));
    }
    if !names.is_empty() {
        args.push("--".into());
        args.extend(names);
        if exact {
            // A test asked for by its name runs even when it is ignored.
            args.extend(words(&["--exact", "--include-ignored"]));
        }
    }
    let mut plan = Plan::new("cargo", args, &dir, root);
    plan.live = Live::Cargo {
        modules: Arc::new(found),
        several,
    };
    Ok(plan)
}

/// The arguments of cargo that run the program whose root is `file`, with its folder.
pub fn cargo_program(file: &Path, root: &Path) -> Option<(PathBuf, Vec<String>)> {
    let dir = up(file, root).find(|d| has(d, &["Cargo.toml"]))?;
    let package = cargo::read_package(dir, root)?;
    let target = package.targets.iter().find(|t| {
        matches!(t.kind, cargo::Kind::Bin | cargo::Kind::Example)
            && t.path
                .as_deref()
                .is_some_and(|p| modules::normalize(p) == file)
    })?;
    Some((dir.to_path_buf(), target.args()))
}

// ---- JavaScript and TypeScript -----------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Js {
    Vitest,
    Jest,
    Node,
    Bun,
}

/// The runner of a file: the one it imports, else the one of the nearest `package.json` that
/// has one. With the folder to run it in.
pub fn js_runner(file: &Path, root: &Path) -> Option<(Js, PathBuf)> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let imports = |m: &str| text.contains(&format!("'{m}'")) || text.contains(&format!("\"{m}\""));
    for (module, runner) in [
        ("node:test", Js::Node),
        ("bun:test", Js::Bun),
        ("vitest", Js::Vitest),
        ("@jest/globals", Js::Jest),
    ] {
        if imports(module) {
            let dir = up(file, root).find(|d| has(d, &["package.json"]));
            return Some((runner, dir.unwrap_or(root).to_path_buf()));
        }
    }
    up(file, root).find_map(|dir| {
        let text = std::fs::read_to_string(dir.join("package.json")).ok()?;
        let package: serde_json::Value = serde_json::from_str(&text).ok()?;
        let depends = |name: &str| {
            ["devDependencies", "dependencies"]
                .iter()
                .any(|k| package[*k].get(name).is_some())
        };
        let script = package["scripts"]["test"].as_str().unwrap_or("");
        let runner = if depends("vitest") {
            Js::Vitest
        } else if depends("jest") || package.get("jest").is_some() {
            Js::Jest
        } else if script.contains("bun test") {
            Js::Bun
        } else if script.contains("node --test") {
            Js::Node
        } else {
            return None;
        };
        Some((runner, dir.to_path_buf()))
    })
}

/// The expression that takes a pick by its full name.
fn js_pattern(pick: &Pick, runner: Js) -> String {
    // Node.js compares it with the name of the test alone, without its groups.
    let names = match runner {
        Js::Node => &pick.path[pick.path.len() - 1..],
        _ => &pick.path[..],
    };
    let names: Vec<String> = names
        .iter()
        .map(|n| match pick.many || runner == Js::Bun {
            true => title_pattern(n),
            false => regex::escape(n),
        })
        .collect();
    // Vitest puts ` > ` between the groups, or a space in its older versions.
    let between = match runner {
        Js::Vitest => "(?: >)? ",
        _ => " ",
    };
    let end = match pick.suite && runner != Js::Node {
        true => between,
        false => "$",
    };
    format!("^{}{end}", names.join(between))
}

fn javascript(request: &Request, file: &Path) -> Result<Plan, String> {
    let root = &request.root;
    let (runner, dir) =
        js_runner(file, root).ok_or_else(|| tr!("testing.no_js_runner").to_string())?;
    let mut files: Vec<String> = Vec::new();
    for pick in &request.picks {
        let name = relative(&pick.file, &dir);
        if !files.contains(&name) {
            files.push(name);
        }
    }
    // A whole file takes all its tests.
    let some = !request.picks.is_empty() && request.picks.iter().all(|p| !p.path.is_empty());
    let pattern = some.then(|| {
        let all: Vec<String> = (request.picks.iter())
            .map(|p| js_pattern(p, runner))
            .collect();
        all.join("|")
    });
    // The script of a package, found as Node.js does. Run with `node`, it needs no `.cmd`,
    // whose arguments Windows reads its own way.
    let script = |name: &str| {
        dir.ancestors()
            .map(|d| d.join("node_modules").join(name))
            .find(|p| p.is_file())
            .map(|p| absolute(&p))
            .ok_or_else(|| tr!("testing.not_installed").to_string())
    };
    let json = matches!(runner, Js::Vitest | Js::Jest);
    let (given, read) = report_file(root, if json { "json" } else { "xml" });
    let mut args;
    match runner {
        Js::Vitest => {
            args = vec![script("vitest/vitest.mjs")?, "run".into()];
            args.extend(files);
            args.extend(words(&["--reporter=default", "--reporter=json"]));
            args.push(format!("--outputFile.json={given}"));
            if let Some(pattern) = pattern {
                args.extend(["-t".into(), pattern]);
            }
        }
        Js::Jest => {
            args = vec![script("jest/bin/jest.js")?];
            args.extend(words(&["--json", "--testLocationInResults"]));
            args.push(format!("--outputFile={given}"));
            if let Some(pattern) = pattern {
                args.extend(["-t".into(), pattern]);
            }
            if !files.is_empty() {
                args.push("--runTestsByPath".into());
                args.extend(files);
            }
        }
        Js::Node => {
            args = words(&[
                "--test",
                "--test-reporter=spec",
                "--test-reporter-destination=stdout",
                "--test-reporter=junit",
            ]);
            args.push(format!("--test-reporter-destination={given}"));
            if let Some(pattern) = pattern {
                args.push(format!("--test-name-pattern={pattern}"));
            }
            args.extend(files);
        }
        Js::Bun => {
            args = words(&["test"]);
            // Without `./`, Bun takes a name as a filter.
            args.extend(files.iter().map(|f| format!("./{f}")));
            args.push("--reporter=junit".into());
            args.push(format!("--reporter-outfile={given}"));
            if let Some(pattern) = pattern {
                args.extend(["-t".into(), pattern]);
            }
        }
    }
    let program = if runner == Js::Bun { "bun" } else { "node" };
    let mut plan = Plan::new(program, args, &dir, root);
    plan.report = if json {
        Report::Jest(read)
    } else {
        Report::Junit(read, Flavor::Nested)
    };
    Ok(plan)
}

// ---- Python ------------------------------------------------------------------------------

/// The Python of a project: its virtual environment, its runtime, else the one of the PATH.
fn python_program(dir: &Path, root: &Path) -> String {
    if crate::wsl::parse(root).is_some() {
        return [".venv", "venv"]
            .iter()
            .map(|v| root.join(v).join("bin").join("python"))
            .find(|p| p.exists())
            .map_or_else(|| "python3".to_string(), |p| absolute(&p));
    }
    let fallback = if cfg!(windows) { "python" } else { "python3" };
    runtimes::install::python(dir)
        .or_else(|| runtimes::install::python(root))
        .map_or_else(
            || fallback.to_string(),
            |p| p.to_string_lossy().into_owned(),
        )
}

fn python(request: &Request, file: Option<&Path>) -> Result<Plan, String> {
    let root = &request.root;
    let dir = file
        .and_then(|f| up(f, root).skip(1).find(|d| has(d, PYTEST)))
        .unwrap_or(root);
    let (given, read) = report_file(root, "xml");
    let mut args = words(&["-m", "pytest", "-v", "--color=no"]);
    // The older form of the report has the file of each test.
    args.extend(words(&["-o", "junit_family=xunit1"]));
    args.push(format!("--junitxml={given}"));
    for pick in &request.picks {
        args.push(pick.id.clone().unwrap_or_else(|| {
            let mut name = vec![relative(&pick.file, dir)];
            name.extend(pick.path.iter().cloned());
            name.join("::")
        }));
    }
    let mut plan = Plan::new(python_program(dir, root), args, dir, root);
    plan.live = Live::Pytest;
    plan.report = Report::Junit(read, Flavor::Pytest);
    Ok(plan)
}

// ---- Go ----------------------------------------------------------------------------------

/// The `-run` (or `-bench`) expression of picks: `^(TestA|TestB)$`, or `^TestA$/^case$` for one
/// subtest.
pub fn go_pattern(picks: &[&Pick]) -> Option<String> {
    let anchored = |name: &str| format!("^{}$", regex::escape(name));
    if let [pick] = picks
        && pick.path.len() > 1
    {
        // Go writes a subtest's spaces as underscores.
        let levels: Vec<String> = (pick.path.iter())
            .map(|n| anchored(&n.replace(' ', "_")))
            .collect();
        return Some(levels.join("/"));
    }
    let mut names: Vec<String> = Vec::new();
    for pick in picks {
        if let Some(first) = pick.path.first()
            && !names.contains(first)
        {
            names.push(first.clone());
        }
    }
    match names.as_slice() {
        [] => None,
        [one] => Some(anchored(one)),
        _ => {
            let all: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
            Some(format!("^({})$", all.join("|")))
        }
    }
}

fn go(request: &Request, file: &Path) -> Result<Plan, String> {
    let root = &request.root;
    let module = crate::languages::go::module_dir(file, root)
        .ok_or_else(|| tr!("testing.no_go_module").to_string())?;
    let module_path = std::fs::read_to_string(module.join("go.mod"))
        .ok()
        .and_then(|text| crate::languages::go::module_path(&text).map(str::to_string))
        .unwrap_or_default();
    let mut args = words(&["test", "-json"]);
    // The tests of whole files are their functions, to run only them.
    let mut picks: Vec<Pick> = Vec::new();
    for pick in &request.picks {
        if pick.path.is_empty() {
            let text = std::fs::read_to_string(&pick.file).unwrap_or_default();
            let found = super::targets::find(&pick.file, "go", &text);
            picks.extend(
                found
                    .into_iter()
                    .filter(|t| t.kind == super::targets::Kind::Test)
                    .map(|t| Pick {
                        file: pick.file.clone(),
                        path: t.path,
                        suite: false,
                        many: t.many,
                        id: None,
                    }),
            );
        } else {
            picks.push(pick.clone());
        }
    }
    let mut packages: Vec<String> = Vec::new();
    for pick in &picks {
        let dir = pick.file.parent().unwrap_or(&module);
        let relative = relative(dir, &module);
        let package = if relative.is_empty() {
            ".".to_string()
        } else {
            format!("./{relative}")
        };
        if !packages.contains(&package) {
            packages.push(package);
        }
    }
    if request.picks.is_empty() {
        packages.push("./...".into());
    } else if picks.is_empty() {
        return Err(tr!("testing.no_tests").into());
    }
    let is_bench = |p: &&Pick| {
        p.path
            .first()
            .is_some_and(|n| super::targets::go_test_kind(n) == Some("Benchmark"))
    };
    let benchmarks: Vec<&Pick> = picks.iter().filter(is_bench).collect();
    let others: Vec<&Pick> = picks.iter().filter(|p| !is_bench(p)).collect();
    if !benchmarks.is_empty() {
        args.push("-bench".into());
        args.extend(go_pattern(&benchmarks));
        // Only the benchmarks, unless tests were asked for too.
        if others.is_empty() {
            args.extend(["-run".into(), "^$".into()]);
        }
    }
    if let Some(pattern) = go_pattern(&others) {
        args.extend(["-run".into(), pattern]);
    }
    args.extend(packages);
    let mut plan = Plan::new("go", args, &module, root);
    plan.live = Live::GoTest {
        module,
        path: module_path,
    };
    Ok(plan)
}

// ---- Java --------------------------------------------------------------------------------

/// The class of a pick as the JVM names it, and its method.
fn java_name(pick: &Pick) -> (String, Option<String>) {
    let text = std::fs::read_to_string(&pick.file).unwrap_or_default();
    let (classes, method) = match pick.path.split_last() {
        None => {
            let stem = pick.file.file_stem().unwrap_or_default();
            (stem.to_string_lossy().into_owned(), None)
        }
        Some(_) if pick.suite => (pick.path.join("$"), None),
        Some((method, classes)) => {
            // `adds(int)[1]`: the runner takes the method.
            let method = method.split(['(', '[']).next().unwrap_or(method).trim();
            (classes.join("$"), Some(method.to_string()))
        }
    };
    let package = java_package(&text);
    let class = match package.is_empty() {
        true => classes,
        false => format!("{package}.{classes}"),
    };
    (class, method)
}

/// The program as Windows starts it: `mvn` is `mvn.cmd` there, which is not found by itself.
fn on_path(name: String) -> String {
    if !cfg!(windows) || name.contains(['/', '\\']) {
        return name;
    }
    let paths = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&paths)
        .flat_map(|d| ["exe", "cmd", "bat"].map(|e| d.join(format!("{name}.{e}"))))
        .find(|p| p.is_file())
        .map_or(name, |p| p.to_string_lossy().into_owned())
}

/// The wrapper of a build (`mvnw`, `gradlew`) in a distribution of WSL, else the program.
fn wsl_wrapper(dir: &Path, root: &Path, wrapper: &str, program: &str) -> String {
    up(dir, root)
        .map(|d| d.join(wrapper))
        .find(|p| p.is_file())
        .map_or_else(|| program.to_string(), |p| absolute(&p))
}

fn java(request: &Request, file: &Path) -> Result<Plan, String> {
    let root = &request.root;
    let whole = request.picks.is_empty();
    let built = |d: &Path| has(d, MAVEN) || has(d, GRADLE);
    let module = if whole && built(root) {
        root.as_path()
    } else {
        up(file, root)
            .skip(1)
            .find(|d| built(d))
            .ok_or_else(|| tr!("testing.no_java_build").to_string())?
    };
    let names: Vec<_> = request.picks.iter().map(java_name).collect();
    if has(module, MAVEN) {
        maven(request, module, &names)
    } else {
        gradle(request, module, &names)
    }
}

fn maven(
    request: &Request,
    module: &Path,
    names: &[(String, Option<String>)],
) -> Result<Plan, String> {
    let root = &request.root;
    let program = match crate::wsl::parse(root) {
        Some(_) => wsl_wrapper(module, root, "mvnw", "mvn"),
        None => on_path(maven::program(module, root)),
    };
    let mut args = words(&["-B", "-Dstyle.color=never"]);
    if names.is_empty() {
        args.push("--fail-at-end".into());
    } else {
        let tests: Vec<String> = names
            .iter()
            .map(|(class, method)| match method {
                Some(method) => format!("{class}#{method}"),
                None => class.clone(),
            })
            .collect();
        args.push(format!("-Dtest={}", tests.join(",")));
        args.push("-Dsurefire.failIfNoSpecifiedTests=false".into());
    }
    args.push("test".into());
    let mut folders = vec![module.to_path_buf()];
    if names.is_empty() {
        let poms = maven::scan(root);
        folders.extend(
            poms.iter()
                .filter_map(|p| Some(root.join(&p.rel).parent()?.to_path_buf())),
        );
        folders.sort();
        folders.dedup();
    }
    let mut plan = Plan::new(program, args, module, root);
    plan.report = Report::Folders(
        folders
            .iter()
            .map(|d| d.join("target").join("surefire-reports"))
            .collect(),
    );
    Ok(plan)
}

/// Maven running the `main` of a class: the folder, the program and its arguments.
pub fn maven_program(
    file: &Path,
    path: &[String],
    root: &Path,
) -> Option<(PathBuf, String, Vec<String>)> {
    let module = up(file, root).skip(1).find(|d| has(d, MAVEN))?;
    let pick = Pick {
        file: file.to_path_buf(),
        path: path.to_vec(),
        suite: false,
        many: false,
        id: None,
    };
    let (class, _) = java_name(&pick);
    let mut args = words(&["-q", "compile", "exec:java"]);
    args.push(format!("-Dexec.mainClass={class}"));
    Some((module.to_path_buf(), maven::program(module, root), args))
}

fn gradle(
    request: &Request,
    module: &Path,
    names: &[(String, Option<String>)],
) -> Result<Plan, String> {
    let root = &request.root;
    let build = up(module, root)
        .find(|d| has(d, GRADLE_ROOT))
        .unwrap_or(module);
    let program = match crate::wsl::parse(root) {
        Some(_) => wsl_wrapper(build, build, "gradlew", "gradle"),
        None => on_path(gradle::program(build)),
    };
    // Without `cleanTest`, Gradle does not run again the tests whose code did not change.
    let mut args = words(&["--console=plain"]);
    let mut projects = vec![module.to_path_buf()];
    if names.is_empty() {
        args.extend(words(&["cleanTest", "test", "--continue"]));
        projects = gradle::scan(build).into_iter().map(|p| p.dir).collect();
    } else {
        let mut project = String::new();
        if let Ok(path) = module.strip_prefix(build) {
            for part in path.components() {
                project.push(':');
                project.push_str(&part.as_os_str().to_string_lossy());
            }
        }
        args.push(format!("{project}:cleanTest"));
        args.push(format!("{project}:test"));
        for (class, method) in names {
            args.push("--tests".into());
            args.push(match method {
                Some(method) => format!("{class}.{method}"),
                None => class.clone(),
            });
        }
    }
    let mut plan = Plan::new(program, args, build, root);
    plan.report = Report::Folders(
        projects
            .iter()
            .map(|d| d.join("build").join("test-results").join("test"))
            .collect(),
    );
    Ok(plan)
}

/// The source of a Java class (`com.acme.OuterTest$Inner`), in the module that wrote `report`.
pub fn java_source(class: &str, report: &Path) -> Option<PathBuf> {
    let outer = class.split('$').next().unwrap_or(class).replace('.', "/");
    // `<module>/target/surefire-reports/…`, `<module>/build/test-results/test/…`.
    report.ancestors().take(6).find_map(|dir| {
        [
            "src/test/java",
            "src/integrationTest/java",
            "src/main/java",
            "src/test/kotlin",
            "src/integrationTest/kotlin",
            "src/main/kotlin",
        ]
        .iter()
        .flat_map(|s| ["java", "kt"].map(|e| dir.join(s).join(format!("{outer}.{e}"))))
        .find(|p| p.is_file())
        .map(|p| p.components().collect())
    })
}

// ---- .NET --------------------------------------------------------------------------------

/// The filter of `dotnet test` that takes a pick: `FullyQualifiedName~Acme.CalcTests.Adds`.
pub fn dotnet_filter(pick: &Pick, namespace: &str) -> String {
    let (classes, method) = match pick.path.split_last() {
        Some(_) if pick.suite => (pick.path.join("+"), None),
        Some((method, classes)) => (classes.join("+"), Some(method.as_str())),
        None => (String::new(), None),
    };
    let mut name = match namespace.is_empty() {
        true => classes,
        false => format!("{namespace}.{classes}"),
    };
    if let Some(method) = method {
        // `Adds(1, 2)`: the runner names the method.
        let method = method.split('(').next().unwrap_or(method).trim();
        name = format!("{name}.{method}");
    }
    // Several tests of a theory share the name of the method, with their arguments after it.
    match method.is_some() && !pick.many {
        true => format!("FullyQualifiedName={name}"),
        false => format!("FullyQualifiedName~{name}"),
    }
}

/// The namespace of the declarations of a C# file named by `path` (its classes).
fn csharp_namespace(file: &Path, path: &[String]) -> String {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let decls = crate::languages::csharp::analysis::declarations(&text);
    let first = path.first();
    decls
        .iter()
        .find(|d| d.parents.is_empty() && Some(&d.name) == first)
        .map(|d| d.namespace.clone())
        .unwrap_or_default()
}

fn dotnet(request: &Request, file: Option<&Path>) -> Result<Plan, String> {
    let root = &request.root;
    // The project of the file, else the solution or the project of the root.
    let target = file
        .and_then(|f| crate::languages::csharp::project_of(f, root))
        .or_else(|| crate::languages::csharp::server_solution(root))
        .or_else(|| crate::languages::csharp::projects(root).into_iter().next())
        .ok_or_else(|| tr!("testing.no_dotnet_project").to_string())?;
    let (given, read) = report_file(root, "trx");
    let given = PathBuf::from(given);
    let folder = given.parent().map(absolute).unwrap_or_default();
    let name = given
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut args = vec!["test".to_string(), relative(&target, root)];
    args.extend(["--logger".into(), format!("trx;LogFileName={name}")]);
    args.extend(["--results-directory".into(), folder]);
    let filters: Vec<String> = request
        .picks
        .iter()
        .filter(|p| !p.path.is_empty())
        .map(|p| match &p.id {
            Some(id) => format!("FullyQualifiedName={id}"),
            None => dotnet_filter(p, &csharp_namespace(&p.file, &p.path)),
        })
        .collect();
    if !filters.is_empty() {
        args.extend(["--filter".into(), filters.join("|")]);
    }
    let mut plan = Plan::new("dotnet", args, root, root);
    plan.report = Report::Trx(read);
    Ok(plan)
}

/// The C# file that declares a class (`Acme.Tests.CalcTests`), in the project.
pub fn csharp_source(class: &str, root: &Path) -> Option<PathBuf> {
    let outer = class.split('+').next().unwrap_or(class);
    let short = outer.rsplit('.').next().unwrap_or(outer);
    let mut stack = vec![root.to_path_buf()];
    let mut seen = 0;
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            if path.is_dir() {
                if !name.starts_with('.')
                    && !matches!(name.as_str(), "bin" | "obj" | "node_modules")
                {
                    stack.push(path);
                }
                continue;
            }
            if !name.ends_with(".cs") {
                continue;
            }
            seen += 1;
            if seen > 5000 {
                return None;
            }
            let text = std::fs::read_to_string(&path).unwrap_or_default();
            if !text.contains(short) {
                continue;
            }
            let decls = crate::languages::csharp::analysis::declarations(&text);
            let found = decls.iter().any(|d| {
                d.parents.is_empty()
                    && d.name == short
                    && (d.namespace.is_empty() || outer == format!("{}.{short}", d.namespace))
            });
            if found {
                return Some(path);
            }
        }
    }
    None
}

// ---- C and C++ ---------------------------------------------------------------------------

/// The suites of GoogleTest a file declares, in their order.
pub fn gtest_suites(text: &str) -> Vec<String> {
    let mut suites: Vec<String> = Vec::new();
    for (suite, _, _) in text.lines().filter_map(super::targets::gtest_test) {
        if !suites.contains(&suite) {
            suites.push(suite);
        }
    }
    suites
}

/// A name in a regular expression of CTest.
fn ctest_escape(name: &str) -> String {
    name.chars()
        .map(|c| match c.is_alphanumeric() || c == '_' {
            true => c.to_string(),
            false => format!("\\{c}"),
        })
        .collect()
}

/// The expression of `ctest -R` for the picks, by the names `gtest_discover_tests` gives
/// (`Suite.Name`); `suites` reads the suites of a file. None: all the tests.
pub fn ctest_filter(picks: &[&Pick], suites: &dyn Fn(&Path) -> Vec<String>) -> Option<String> {
    let mut parts = Vec::new();
    for pick in picks {
        if let Some(id) = &pick.id {
            parts.push(format!("^{}$", ctest_escape(id)));
            continue;
        }
        match pick.path.as_slice() {
            [] => {
                let found = suites(&pick.file);
                if found.is_empty() {
                    return None;
                }
                parts.extend(found.iter().map(|s| format!("^{}\\.", ctest_escape(s))));
            }
            [suite] => parts.push(format!("^{}\\.", ctest_escape(suite))),
            // A parameterized test is `Prefix/Suite.Name/0`.
            [suite, name, ..] if pick.many => parts.push(format!(
                "{}\\.{}(/|$)",
                ctest_escape(suite),
                ctest_escape(name)
            )),
            [suite, name, ..] => parts.push(format!(
                "^{}\\.{}$",
                ctest_escape(suite),
                ctest_escape(name)
            )),
        }
    }
    (!parts.is_empty()).then(|| parts.join("|"))
}

/// The `--gtest_filter` of the picks; None: all the tests of the program.
pub fn gtest_filter(picks: &[&Pick], suites: &dyn Fn(&Path) -> Vec<String>) -> Option<String> {
    let mut parts = Vec::new();
    for pick in picks {
        if let Some(id) = &pick.id {
            parts.push(id.clone());
            continue;
        }
        match pick.path.as_slice() {
            [] => {
                let found = suites(&pick.file);
                if found.is_empty() {
                    return None;
                }
                parts.extend(found.iter().map(|s| format!("{s}.*")));
            }
            [suite] => parts.push(format!("{suite}.*")),
            [suite, name, ..] if pick.many => parts.push(format!("*{suite}.{name}*")),
            [suite, name, ..] => parts.push(format!("{suite}.{name}")),
        }
    }
    (!parts.is_empty()).then(|| parts.join(":"))
}

/// The tests of a CMake project: CTest when it has them (`enable_testing()`), else the program
/// of GoogleTest that holds the file. Built first, in Debug.
fn cpp(request: &Request, file: &Path) -> Result<Plan, String> {
    use crate::languages::cpp::build::{self, System};
    let root = &request.root;
    let System::CMake { source, build } = build::system_of(file, root) else {
        return Err(tr!("testing.no_runner").into());
    };
    let picks: Vec<&Pick> = request.picks.iter().collect();
    let suites = |f: &Path| gtest_suites(&std::fs::read_to_string(f).unwrap_or_default());
    build::query_targets(&build);
    let mut steps = build::cmake_steps(&source, &build);
    let (name, report) = report_file(root, "xml");
    if build::enables_testing(&source, file) {
        let mut args = vec!["--test-dir".to_string(), relative(&build, &source)];
        args.extend(words(&[
            "-C",
            "Debug",
            "--output-on-failure",
            "--output-junit",
        ]));
        args.push(name);
        if let Some(filter) = ctest_filter(&picks, &suites) {
            args.push("-R".into());
            args.push(filter);
        }
        let mut plan = Plan::new("ctest", args, &source, root);
        plan.before = steps.into_iter().map(|s| (s.program, s.args)).collect();
        plan.report = Report::Junit(report, Flavor::Ctest);
        return Ok(plan);
    }
    if suites(file).is_empty() {
        return Err(tr!("testing.no_runner").into());
    }
    // The program of the tests is known once the project is configured.
    if steps.len() > 1 {
        let configure = steps.remove(0);
        let output = build::quiet(&configure.program)
            .args(&configure.args)
            .current_dir(&configure.dir)
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|e| format!("{}: {e}", configure.program))?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            let lines: Vec<&str> = said.lines().collect();
            return Err(lines[lines.len().saturating_sub(12)..].join("\n"));
        }
    }
    let program = build::cmake_program(&source, &build, file)
        .ok_or_else(|| tr!("testing.no_test_program").to_string())?;
    let mut args = vec![format!("--gtest_output=xml:{name}")];
    if let Some(filter) = gtest_filter(&picks, &suites) {
        args.push(format!("--gtest_filter={filter}"));
    }
    let mut plan = Plan::new(program.to_string_lossy(), args, &source, root);
    plan.before = steps.into_iter().map(|s| (s.program, s.args)).collect();
    plan.report = Report::Junit(report, Flavor::Gtest);
    Ok(plan)
}

#[cfg(test)]
#[path = "../../../test/features/testing/command_tests.rs"]
mod tests;
