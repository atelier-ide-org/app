//! Debugging a program built from C or C++ with codelldb, as Rust is: a run configuration that
//! starts an executable of the project (`./build/app`, `build\app.exe`) launches it under the
//! debugger, with the debug information its build put in it. A file of C or C++ is first built
//! as it runs (`languages::cpp::build`: CMake in Debug, make, Meson, else the file alone with
//! `-g`), then its program is debugged.

use super::{Adapter, Connection, Start, install, text};
use crate::{features::testing::modules, languages::cpp::build};
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::Stdio,
};

/// The executable a command starts with, when it is a file of the project and a native
/// program: a path (`./build/app`, `build\app.exe`) to a file that exists, an `.exe` on
/// Windows, a file without extension elsewhere.
pub fn executable(program: &str, dir: &Path) -> Option<PathBuf> {
    if !program.contains(['/', '\\']) {
        return None;
    }
    let path = modules::normalize(&dir.join(program));
    let extension = path.extension().map(|e| e.to_string_lossy().to_lowercase());
    let native = match extension.as_deref() {
        Some("exe") => true,
        None => !cfg!(windows),
        Some(_) => false,
    };
    (native && path.is_file() && !is_script(&path)).then_some(path)
}

/// A file that starts with `#!` (`./gradlew`) is a script, not a program to debug.
fn is_script(path: &Path) -> bool {
    use std::io::Read;
    let mut start = [0u8; 2];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut start))
        .is_ok_and(|()| &start == b"#!")
}

/// The `launch` request of codelldb for a C or C++ program.
pub fn launch(title: &str, program: &Path, args: &[String], cwd: &Path, env: Value) -> Value {
    json!({
        "type": "lldb",
        "request": "launch",
        "name": title,
        "program": text(program),
        "args": args,
        "cwd": text(cwd),
        "env": env,
        "terminal": "console",
        "sourceLanguages": ["cpp"],
    })
}

/// The program of a file of C or C++, built first.
pub(super) fn prepare_file(mut start: Start, file: &Path) -> Result<Adapter, String> {
    let adapter = install::codelldb(start.progress)?;
    let plan = build::plan(file, start.root)?;
    for step in &plan.steps {
        run_step(&start, step)?;
    }
    let program = build::locate(&plan, file).ok_or_else(|| tr!("cpp.no_program").to_string())?;
    start.dir = plan.cwd.clone();
    launch_with(&start, adapter, program, &[])
}

/// A step of the build, its last lines in the error when it fails.
fn run_step(start: &Start, step: &build::Step) -> Result<(), String> {
    let shown = std::iter::once(step.program.as_str())
        .chain(step.args.iter().map(String::as_str))
        .collect::<Vec<_>>()
        .join(" ");
    (start.progress)(trf!("debugging.adapters.building_native", command = shown));
    let mut child = build::quiet(&step.program)
        .args(&step.args)
        .current_dir(&step.dir)
        .envs(super::environment(start.root))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("{}: {e}", step.program))?;
    let stderr = child.stderr.take();
    let errors = std::thread::spawn(move || {
        let mut lines = Vec::new();
        if let Some(stderr) = stderr {
            lines.extend(BufReader::new(stderr).lines().map_while(Result::ok));
        }
        lines
    });
    let mut lines: Vec<String> = Vec::new();
    if let Some(stdout) = child.stdout.take() {
        lines.extend(BufReader::new(stdout).lines().map_while(Result::ok));
    }
    let status = child.wait().map_err(|e| format!("{}: {e}", step.program))?;
    lines.extend(errors.join().unwrap_or_default());
    if status.success() {
        return Ok(());
    }
    let said: Vec<&str> = (lines.iter().map(String::as_str))
        .filter(|l| !l.trim().is_empty())
        .collect();
    Err(trf!(
        "debugging.adapters.build_failed",
        errors = said[said.len().saturating_sub(20)..].join("\n")
    ))
}

pub(super) fn prepare(start: &Start, program: PathBuf, args: &[String]) -> Result<Adapter, String> {
    let adapter = install::codelldb(start.progress)?;
    launch_with(start, adapter, program, args)
}

fn launch_with(
    start: &Start,
    adapter: PathBuf,
    program: PathBuf,
    args: &[String],
) -> Result<Adapter, String> {
    let port = super::free_port()?;
    Ok(Adapter {
        id: "codelldb",
        program: Some(adapter),
        args: vec![
            "--port".into(),
            port.to_string(),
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
        arguments: launch(&start.title, &program, args, &start.dir, start.env()),
        companion: None,
    })
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/native_tests.rs"]
mod tests;
