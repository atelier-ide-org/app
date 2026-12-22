//! Debugging Python with debugpy: its adapter is a module the Python of the project runs
//! (`python -m debugpy.adapter`), spoken to over its standard streams. When that Python does
//! not have debugpy, the IDE keeps one in its own data folder, given through `PYTHONPATH`:
//! nothing is installed in the environment of the user.

use super::{Adapter, Connection, Start, command, install, text};
use crate::{features::testing::modules, plugins::builtins::runtimes::install as runtimes};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

/// What a command of Python debugs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    /// The Python the command names by its path; else the one of the project runs.
    pub interpreter: Option<String>,
    /// The script, or else the module (`-m`).
    pub program: Option<String>,
    pub module: Option<String>,
    /// The options of Python itself (`-u`, `-X dev`).
    pub python_args: Vec<String>,
    /// The arguments of the script or of the module.
    pub args: Vec<String>,
}

/// Whether a command that starts with the program `name` is one of Python.
pub fn is_program(name: &str) -> bool {
    name == "py" || name == "uv" || is_python(name)
}

/// `python`, `python3`, `python3.12`, `pypy3`.
fn is_python(name: &str) -> bool {
    ["python", "pypy"].iter().any(|start| {
        (name.strip_prefix(start))
            .is_some_and(|rest| rest.chars().all(|c| c.is_ascii_digit() || c == '.'))
    })
}

/// Reads a command of Python, cut into words: `python x.py`, `python -m module`, `py x.py`,
/// and the same after `uv run`. The error is a message for the user.
pub fn parse(words: &[String]) -> Result<Plan, String> {
    let unsupported = || super::unsupported(words);
    let first = words.first().ok_or_else(unsupported)?;
    let name = command::name(first);
    let mut rest = &words[1..];
    let mut plan = Plan::default();
    if name == "uv" {
        if rest.first().map(String::as_str) != Some("run") {
            return Err(unsupported());
        }
        rest = &rest[1..];
        match rest.first() {
            Some(word) if is_python(&command::name(word)) => rest = &rest[1..],
            Some(word) if word == "-m" || !word.starts_with('-') => {}
            _ => return Err(unsupported()),
        }
    } else if first.contains(['/', '\\']) {
        plan.interpreter = Some(first.clone());
    }
    let mut rest = rest.iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "-m" => {
                plan.module = Some(rest.next().ok_or_else(unsupported)?.clone());
                break;
            }
            "-c" | "-" | "-i" | "-h" | "--help" | "-V" | "--version" => return Err(unsupported()),
            "-W" | "-X" => {
                plan.python_args.push(word.clone());
                plan.python_args.extend(rest.next().cloned());
            }
            // The version asked to the launcher of Windows: the Python of the project runs.
            flag if name == "py" && flag.starts_with('-') && is_version(flag) => {}
            flag if flag.starts_with('-') => plan.python_args.push(word.clone()),
            _ => {
                plan.program = Some(word.clone());
                break;
            }
        }
    }
    if plan.program.is_none() && plan.module.is_none() {
        return Err(unsupported());
    }
    plan.args = rest.cloned().collect();
    Ok(plan)
}

/// `-3`, `-3.12`, `-V:3.12`: an option of `py`.
fn is_version(flag: &str) -> bool {
    flag.starts_with("-V:") || flag[1..].starts_with(|c: char| c.is_ascii_digit())
}

/// The `launch` request of debugpy.
pub fn launch(title: &str, plan: &Plan, cwd: &Path, python: &Path, env: Value) -> Value {
    let mut arguments = json!({
        "type": "debugpy",
        "request": "launch",
        "name": title,
        "cwd": text(cwd),
        "args": plan.args,
        "env": env,
        "python": text(python),
        "pythonArgs": plan.python_args,
        // Its output comes as events; no terminal is asked to the IDE.
        "console": "internalConsole",
        "justMyCode": true,
    });
    match (&plan.module, &plan.program) {
        (Some(module), _) => arguments["module"] = json!(module),
        (None, Some(program)) => {
            arguments["program"] = json!(text(&modules::normalize(&cwd.join(program))));
        }
        (None, None) => {}
    }
    arguments
}

pub(super) fn prepare_file(start: Start, file: &Path) -> Result<Adapter, String> {
    let plan = Plan {
        program: Some(text(file)),
        ..Plan::default()
    };
    prepare(&start, plan)
}

pub(super) fn prepare(start: &Start, plan: Plan) -> Result<Adapter, String> {
    let python = match &plan.interpreter {
        Some(interpreter) => modules::normalize(&start.dir.join(interpreter)),
        None => project_python(&start.dir, start.root)?,
    };
    let env = adapter_env(&python, start.root, start.progress)?;
    Ok(Adapter {
        id: "debugpy",
        arguments: launch(&start.title, &plan, &start.dir, &python, start.env()),
        program: Some(python),
        args: vec!["-m".into(), "debugpy.adapter".into()],
        cwd: start.dir.clone(),
        env,
        connection: Connection::Stdio,
        attach: false,
        companion: None,
    })
}

/// The environment of debugpy run by `python`: the one of the project, with debugpy, installed
/// the first time, importable.
pub(super) fn adapter_env(
    python: &Path,
    root: &Path,
    progress: &dyn Fn(String),
) -> Result<Vec<(String, String)>, String> {
    let mut env = super::environment(root);
    if let Some(folder) = debugpy(python, progress)? {
        let mut paths = vec![folder];
        if let Some(current) = std::env::var_os("PYTHONPATH") {
            paths.extend(std::env::split_paths(&current));
        }
        let joined = std::env::join_paths(paths).map_err(|e| e.to_string())?;
        env.push(("PYTHONPATH".into(), joined.to_string_lossy().into_owned()));
    }
    Ok(env)
}

/// The Python of the project: its virtual environment, its runtime, else the one of the PATH.
pub(super) fn project_python(dir: &Path, root: &Path) -> Result<PathBuf, String> {
    let names: &[&str] = if cfg!(windows) {
        &["python", "python3"]
    } else {
        &["python3", "python"]
    };
    runtimes::python(dir)
        .or_else(|| runtimes::python(root))
        .or_else(|| names.iter().find_map(|name| super::on_path(name)))
        .ok_or_else(|| tr!("debugging.adapters.no_python").to_string())
}

/// The folder `python` imports debugpy from, installed the first time; none when it already
/// has debugpy.
fn debugpy(python: &Path, progress: &dyn Fn(String)) -> Result<Option<PathBuf>, String> {
    // Its version, then whether it has debugpy.
    let script = "import sys; print('%d.%d' % sys.version_info[:2]); import debugpy.adapter";
    let asked = super::hidden(python)
        .args(["-c", script])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| trf!("debugging.adapters.python_failed", error = e))?;
    if asked.status.success() {
        return Ok(None);
    }
    let version = String::from_utf8_lossy(&asked.stdout).trim().to_string();
    if version.is_empty() {
        let said = String::from_utf8_lossy(&asked.stderr);
        let last = said.lines().last().unwrap_or_default();
        return Err(trf!("debugging.adapters.python_failed", error = last));
    }
    // The one pip built for this version of Python, with its compiled parts.
    let own = install::dir()
        .join("debugpy")
        .join(format!("python{version}"));
    let marker = install::debugpy_marker();
    if own.join(&marker).is_file() {
        return Ok(Some(own));
    }
    let wheel = install::dir()
        .join("debugpy")
        .join(install::debugpy_archive().version);
    if wheel.join(&marker).is_file() {
        return Ok(Some(wheel));
    }
    progress(tr!("debugging.adapters.installing_debugpy").into());
    let staging = own.with_file_name(format!(".staging-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    let pip = super::hidden(python)
        .args(["-m", "pip", "install", "--disable-pip-version-check"])
        .args(["--no-input", "--quiet", "--target"])
        .arg(&staging)
        .arg("debugpy")
        .stdin(Stdio::null())
        .output();
    let installed = pip.is_ok_and(|o| o.status.success())
        && staging.join(&marker).is_file()
        && (std::fs::rename(&staging, &own).is_ok() || own.join(&marker).is_file());
    let _ = std::fs::remove_dir_all(&staging);
    if installed {
        return Ok(Some(own));
    }
    // A Python without pip (a virtual environment of uv): the wheel every Python runs.
    install::debugpy(progress).map(Some)
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/python_tests.rs"]
mod tests;
