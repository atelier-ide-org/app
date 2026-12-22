//! Debugging Go with Delve: `dlv dap` listens on a port and builds the program itself, from
//! the package of a `go run` or the tests of a `go test`. Delve is the one of the PATH or of
//! `go install`; when it is missing and Go is there, it is installed the first time with
//! `go install github.com/go-delve/delve/cmd/dlv@latest`.

use super::{Adapter, Connection, Start, text};
use crate::{features::testing::modules, languages::go::server};
use serde_json::{Value, json};
use std::path::Path;

/// What a command of Go debugs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    /// `go test`, else `go run`.
    pub test: bool,
    /// The package, or the `.go` files, from the folder of the command.
    pub program: String,
    /// The options of the build (`-tags x`, `-race`).
    pub build_flags: Vec<String>,
    /// The arguments of the program, or the `-test.` options of the tests.
    pub args: Vec<String>,
}

pub fn is_program(name: &str) -> bool {
    name == "go"
}

/// The options of the build that take the next word as their value.
const WITH_VALUE: [&str; 9] = [
    "-tags",
    "-ldflags",
    "-gcflags",
    "-asmflags",
    "-mod",
    "-o",
    "-p",
    "-C",
    "-modfile",
];

/// The options of `go test` that go to the test binary, with whether they take a value.
const TEST_FLAGS: [(&str, bool); 9] = [
    ("-run", true),
    ("-skip", true),
    ("-bench", true),
    ("-count", true),
    ("-timeout", true),
    ("-v", false),
    ("-short", false),
    ("-failfast", false),
    ("-benchmem", false),
];

/// Reads `go run …` or `go test …`, cut into words. The error is a message for the user.
pub fn parse(words: &[String]) -> Result<Plan, String> {
    let unsupported = || super::unsupported(words);
    let mut plan = Plan {
        test: match words.get(1).map(String::as_str) {
            Some("run") => false,
            Some("test") => true,
            _ => return Err(unsupported()),
        },
        ..Plan::default()
    };
    let mut rest = words[2..].iter();
    let mut programs: Vec<String> = Vec::new();
    while let Some(word) = rest.next() {
        // `go run . a -v`, `go run main.go util.go a`: what follows the package or the files
        // is for the program.
        let files = word.ends_with(".go") && programs.iter().all(|p| p.ends_with(".go"));
        if !plan.test && !programs.is_empty() && !files {
            plan.args.push(word.clone());
            plan.args.extend(rest.by_ref().cloned());
            break;
        }
        if word == "-args" && plan.test {
            plan.args.extend(rest.by_ref().cloned());
            break;
        }
        if let Some(flag) = word.strip_prefix('-').filter(|_| !word.starts_with("--")) {
            let (name, inline) = match flag.split_once('=') {
                Some((name, value)) => (format!("-{name}"), Some(value.to_string())),
                None => (word.clone(), None),
            };
            if plan.test
                && let Some((_, takes)) = TEST_FLAGS.iter().find(|(f, _)| *f == name)
            {
                plan.args.push(format!("-test.{}", &name[1..]));
                if *takes {
                    plan.args.extend(inline.or_else(|| rest.next().cloned()));
                } else if let Some(value) = inline {
                    plan.args.push(value);
                }
                continue;
            }
            plan.build_flags.push(word.clone());
            if inline.is_none() && WITH_VALUE.contains(&name.as_str()) {
                plan.build_flags.extend(rest.next().cloned());
            }
            continue;
        }
        programs.push(word.clone());
    }
    plan.program = match programs.as_slice() {
        [] => ".".into(),
        [one] => one.clone(),
        // Delve builds one package: the folder of the files.
        [first, ..] => Path::new(first)
            .parent()
            .map(|p| p.to_string_lossy().into_owned())
            .filter(|p| !p.is_empty())
            .unwrap_or_else(|| ".".into()),
    };
    if plan.program.contains("...") {
        return Err(unsupported());
    }
    Ok(plan)
}

/// The `launch` request of Delve.
pub fn launch(title: &str, plan: &Plan, cwd: &Path, env: Value) -> Value {
    let program = match plan.program.as_str() {
        // An import path of the module is not a folder: Delve takes it as it is.
        p if p.starts_with('.') || Path::new(p).is_absolute() || p.ends_with(".go") => {
            text(&modules::normalize(&cwd.join(p)))
        }
        p => p.to_string(),
    };
    json!({
        "type": "go",
        "request": "launch",
        "name": title,
        "mode": if plan.test { "test" } else { "debug" },
        "program": program,
        "args": plan.args,
        "cwd": text(cwd),
        "env": env,
        "buildFlags": plan.build_flags.join(" "),
    })
}

/// A file of Go: the tests of its package for a `_test.go`, else the program of its package.
pub(super) fn prepare_file(mut start: Start, file: &Path) -> Result<Adapter, String> {
    let test = file.to_string_lossy().ends_with("_test.go");
    if let Some(dir) = file.parent() {
        start.dir = dir.to_path_buf();
    }
    let plan = Plan {
        test,
        program: ".".into(),
        ..Plan::default()
    };
    prepare(&start, plan)
}

/// Delve, installed the first time when Go is there.
fn delve(progress: &dyn Fn(String)) -> Result<std::path::PathBuf, String> {
    if let Some(dlv) = server::find_tool("dlv") {
        return Ok(dlv);
    }
    let go = server::find_go().ok_or_else(|| tr!("debugging.adapters.no_go").to_string())?;
    progress(tr!("debugging.adapters.installing_delve").into());
    let output = super::hidden(go)
        .args(["install", "github.com/go-delve/delve/cmd/dlv@latest"])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(trf!(
            "debugging.adapters.install_failed",
            name = "Delve",
            error = error.trim()
        ));
    }
    server::find_tool("dlv").ok_or_else(|| tr!("debugging.adapters.no_delve").to_string())
}

pub(super) fn prepare(start: &Start, plan: Plan) -> Result<Adapter, String> {
    let dlv = delve(start.progress)?;
    let port = super::free_port()?;
    Ok(Adapter {
        id: "go",
        program: Some(dlv),
        args: vec!["dap".into(), format!("--listen=127.0.0.1:{port}")],
        cwd: start.dir.clone(),
        env: super::environment(start.root),
        connection: Connection::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        attach: false,
        arguments: launch(&start.title, &plan, &start.dir, start.env()),
        companion: None,
    })
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/go_tests.rs"]
mod tests;
