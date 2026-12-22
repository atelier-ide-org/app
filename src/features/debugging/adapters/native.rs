//! Debugging a program built from C or C++ with codelldb, as Rust is: a run configuration that
//! starts an executable of the project (`./build/app`, `build\app.exe`) launches it under the
//! debugger. Building it stays the job of the project (CMake, make): the IDE debugs what is
//! there, with the debug information the build put in it.

use super::{Adapter, Connection, Start, install, text};
use crate::features::testing::modules;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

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

pub(super) fn prepare(start: &Start, program: PathBuf, args: &[String]) -> Result<Adapter, String> {
    let adapter = install::codelldb(start.progress)?;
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
    })
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/native_tests.rs"]
mod tests;
