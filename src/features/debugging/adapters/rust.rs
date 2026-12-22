//! Debugging Rust with codelldb: the program of a `cargo run` or the test binary of a
//! `cargo test` is built with cargo, which says where it wrote it, and given to the adapter.

use super::{Adapter, Connection, Start, command, install, text, up};
use crate::{features::testing::modules, plugins::builtins::cargo};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::Stdio,
};

/// What a cargo command debugs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// A test binary (`cargo test`), else a program (`cargo run`).
    pub test: bool,
    /// The arguments of the cargo that builds it.
    pub build: Vec<String>,
    /// The arguments of the program.
    pub args: Vec<String>,
}

/// The options of cargo that take the next word as their value.
const WITH_VALUE: [&str; 18] = [
    "-p",
    "--package",
    "--bin",
    "--example",
    "--test",
    "--bench",
    "--exclude",
    "-F",
    "--features",
    "--profile",
    "--target",
    "--target-dir",
    "--manifest-path",
    "--config",
    "--color",
    "-j",
    "--jobs",
    "-Z",
];

/// The options of libtest that take the next word as their value.
const TEST_WITH_VALUE: [&str; 7] = [
    "--skip",
    "--test-threads",
    "--color",
    "--format",
    "--logfile",
    "--shuffle-seed",
    "-Z",
];

/// Reads `cargo run …` or `cargo test …`, cut into words. The error is a message for the user.
pub fn parse(words: &[String]) -> Result<Plan, String> {
    let mut rest = words.get(1..).unwrap_or_default();
    let mut build = Vec::new();
    // `cargo +nightly run`.
    if let Some(toolchain) = rest.first().filter(|w| w.starts_with('+')) {
        build.push(toolchain.clone());
        rest = &rest[1..];
    }
    let test = match rest.first().map(String::as_str) {
        Some("run" | "r") => false,
        Some("test" | "t") => true,
        other => {
            return Err(trf!(
                "debugging.adapters.cargo_command",
                command = other.unwrap_or_default()
            ));
        }
    };
    let (options, after) = command::split_at_separator(&rest[1..]);
    let mut args = Vec::new();
    build.push(if test { "test" } else { "build" }.into());
    let mut options = options.iter();
    while let Some(option) = options.next() {
        if option.starts_with("--message-format") {
            if option == "--message-format" {
                options.next();
            }
        } else if matches!(option.as_str(), "--no-run" | "--no-fail-fast") {
        } else if !option.starts_with('-') {
            // `cargo test name`: the tests to run, which the test binary is told.
            args.push(option.clone());
            if !test {
                // `cargo run a -b`: all that follows is for the program.
                args.extend(options.by_ref().cloned());
            }
        } else {
            build.push(option.clone());
            if WITH_VALUE.contains(&option.as_str()) {
                build.extend(options.next().cloned());
            }
        }
    }
    if test {
        build.push("--no-run".into());
    }
    build.push("--message-format=json".into());
    args.extend(after.iter().cloned());
    Ok(Plan { test, build, args })
}

/// The package of `file` and what debugs the program, the example or the test it is the root of.
pub fn plan_of_file(file: &Path, root: &Path) -> Result<(PathBuf, Plan), String> {
    let no_program = || trf!("debugging.adapters.not_a_program", file = file_name(file));
    let dir = up(file, root)
        .skip(1)
        .find(|d| d.join("Cargo.toml").is_file())
        .ok_or_else(no_program)?;
    let package = cargo::read_package(dir, root).ok_or_else(no_program)?;
    let target = (package.targets.iter())
        .find(|t| {
            matches!(
                t.kind,
                cargo::Kind::Bin | cargo::Kind::Example | cargo::Kind::Test
            ) && (t.path.as_deref()).is_some_and(|p| modules::normalize(p) == file)
        })
        .ok_or_else(no_program)?;
    let mut words = vec!["cargo".to_string()];
    words.extend(target.args());
    Ok((dir.to_path_buf(), parse(&words)?))
}

fn file_name(file: &Path) -> String {
    (file.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A program cargo built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Artifact {
    /// The name of its target.
    pub name: String,
    /// Built to run the tests of its target.
    pub test: bool,
    pub executable: PathBuf,
    /// The folder of its package.
    pub package: PathBuf,
}

/// What the messages of a `cargo … --message-format=json` told.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Built {
    pub artifacts: Vec<Artifact>,
    /// The errors of the compiler, as it shows them.
    pub errors: Vec<String>,
}

impl Built {
    /// Takes a line of the output of cargo. Returns the name of the crate it says is compiled.
    pub fn read(&mut self, line: &str) -> Option<String> {
        let message: Value = serde_json::from_str(line).ok()?;
        match message["reason"].as_str()? {
            "compiler-artifact" => {
                let name = message["target"]["name"].as_str()?.to_string();
                // A build script is a program too, but not one of the package.
                let script = (message["target"]["kind"].as_array())
                    .is_some_and(|k| k.iter().any(|k| k == "custom-build"));
                if let Some(executable) = message["executable"].as_str().filter(|_| !script) {
                    let manifest = message["manifest_path"].as_str().unwrap_or_default();
                    self.artifacts.push(Artifact {
                        name: name.clone(),
                        test: message["profile"]["test"].as_bool().unwrap_or(false),
                        executable: PathBuf::from(executable),
                        package: (Path::new(manifest).parent())
                            .map(Path::to_path_buf)
                            .unwrap_or_default(),
                    });
                }
                Some(name)
            }
            "compiler-message" => {
                let message = &message["message"];
                if message["level"].as_str() == Some("error") {
                    let rendered = message["rendered"].as_str();
                    let text = rendered.or(message["message"].as_str())?;
                    self.errors.push(text.trim_end().to_string());
                }
                None
            }
            _ => None,
        }
    }

    /// The programs that can be the one of `plan`.
    pub fn candidates(&self, plan: &Plan) -> Vec<&Artifact> {
        (self.artifacts.iter())
            .filter(|a| a.test == plan.test)
            .collect()
    }
}

/// The names of the tests the arguments of a test binary ask for, and whether they are whole
/// names (`--exact`).
pub fn test_filters(args: &[String]) -> (Vec<&str>, bool) {
    let mut filters = Vec::new();
    let exact = args.iter().any(|a| a == "--exact");
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if TEST_WITH_VALUE.contains(&arg.as_str()) {
            args.next();
        } else if !arg.starts_with('-') {
            filters.push(arg.as_str());
        }
    }
    (filters, exact)
}

/// Whether a test binary, by what its `--list` wrote, has a test the filters take.
pub fn lists_test(listing: &str, filters: &[&str], exact: bool) -> bool {
    listing
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .any(|name| {
            filters.is_empty()
                || filters.iter().any(|f| match exact {
                    true => name == *f,
                    false => name.contains(f),
                })
        })
}

/// The `launch` request of codelldb.
pub fn launch(title: &str, program: &Path, args: &[String], cwd: &Path, env: Value) -> Value {
    json!({
        "type": "lldb",
        "request": "launch",
        "name": title,
        "program": text(program),
        "args": args,
        "cwd": text(cwd),
        "env": env,
        // Its output comes as events; no terminal is asked to the IDE.
        "terminal": "console",
        "sourceLanguages": ["rust"],
    })
}

pub(super) fn prepare_file(mut start: Start, file: &Path) -> Result<Adapter, String> {
    let (dir, plan) = plan_of_file(file, start.root)?;
    start.dir = dir;
    prepare(&start, plan)
}

pub(super) fn prepare(start: &Start, plan: Plan) -> Result<Adapter, String> {
    let adapter = install::codelldb(start.progress)?;
    let built = build(start, &plan)?;
    let artifact = choose(&built, &plan)?;
    // Cargo runs a program where it is called, and the tests in the folder of their package.
    let cwd = match plan.test {
        true => artifact.package.clone(),
        false => start.dir.clone(),
    };
    let mut env = start.env();
    if env.get("CARGO_MANIFEST_DIR").is_none() {
        env["CARGO_MANIFEST_DIR"] = json!(text(&artifact.package));
    }
    let port = super::free_port()?;
    Ok(Adapter {
        id: "codelldb",
        program: Some(adapter),
        args: vec![
            "--port".into(),
            port.to_string(),
            // The console of the Debug window evaluates expressions, as the other adapters do,
            // rather than taking LLDB commands.
            "--settings".into(),
            json!({"consoleMode": "evaluate"}).to_string(),
        ],
        cwd: start.dir.clone(),
        env: super::environment(start.root),
        connection: Connection::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        attach: false,
        arguments: launch(&start.title, &artifact.executable, &plan.args, &cwd, env),
        companion: None,
    })
}

/// Runs the cargo of `plan` and reads what it built. The error has what the compiler said.
fn build(start: &Start, plan: &Plan) -> Result<Built, String> {
    (start.progress)(tr!("debugging.adapters.building").into());
    let mut command = super::hidden("cargo");
    command
        .args(&plan.build)
        .current_dir(&start.dir)
        .envs(super::environment(start.root))
        .envs(start.env.iter().cloned())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => tr!("debugging.adapters.no_cargo").to_string(),
        _ => format!("cargo: {e}"),
    })?;
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut stderr) = stderr {
            let _ = stderr.read_to_string(&mut text);
        }
        text
    });
    let mut built = Built::default();
    if let Some(stdout) = child.stdout.take() {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(name) = built.read(&line) {
                (start.progress)(trf!("debugging.adapters.compiled", name = name));
            }
        }
    }
    let status = child.wait().map_err(|e| format!("cargo: {e}"))?;
    let stderr = errors.join().unwrap_or_default();
    if status.success() {
        return Ok(built);
    }
    let said = match built.errors.is_empty() {
        // Not an error of the compiler: a wrong option, a broken `Cargo.toml`…
        true => last_lines(&stderr, 12),
        false => built.errors.join("\n\n"),
    };
    Err(trf!("debugging.adapters.build_failed", errors = said))
}

/// The end of what cargo wrote, without the lines of its progress.
fn last_lines(text: &str, count: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .filter(|l| {
            let l = l.trim_start();
            !l.is_empty() && !l.starts_with("Compiling ") && !l.starts_with("Finished ")
        })
        .collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// The program of `plan` among those cargo built.
fn choose(built: &Built, plan: &Plan) -> Result<Artifact, String> {
    let candidates = built.candidates(plan);
    match candidates.as_slice() {
        [] => Err(tr!("debugging.adapters.no_executable").into()),
        [only] => Ok((*only).clone()),
        several if plan.test => {
            // The first test binary that has a test asked for, as `cargo test` would run it.
            let (filters, exact) = test_filters(&plan.args);
            several
                .iter()
                .find(|a| {
                    let listing = super::hidden(&a.executable)
                        .args(["--list", "--format", "terse"])
                        .stdin(Stdio::null())
                        .output();
                    listing.is_ok_and(|o| {
                        lists_test(&String::from_utf8_lossy(&o.stdout), &filters, exact)
                    })
                })
                .map(|a| (*a).clone())
                .ok_or_else(|| tr!("debugging.adapters.no_test").to_string())
        }
        several => {
            let names: Vec<&str> = several.iter().map(|a| a.name.as_str()).collect();
            Err(trf!(
                "debugging.adapters.several_programs",
                names = names.join(", ")
            ))
        }
    }
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/rust_tests.rs"]
mod tests;
