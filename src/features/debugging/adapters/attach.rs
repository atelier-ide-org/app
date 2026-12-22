//! Attaching the debugger to a program that already runs, as IntelliJ's Attach to Process: the
//! local processes, the adapter that can attach to each, and what it is asked.
//!
//! - a native program (Rust, C, C++…): codelldb attaches by the number of the process;
//! - Python: debugpy attaches by the number of the process, putting itself into it (the Python
//!   of the adapter must be the one of the program, or of the same version);
//! - Node.js: js-debug attaches to the inspector of the program. A program started without
//!   `--inspect` is asked to open it, as VS Code does (`process._debugProcess`); its port is the
//!   one of its `--inspect` option, else 9229. An inspector can also be given by its port.

use super::{Adapter, Connection, install, node, python, text};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// The port Node.js opens its inspector on by default.
pub const INSPECTOR_PORT: u16 = 9229;

/// What runs in a process, and so which adapter attaches to it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Native,
    Node,
    Python,
}

/// A process of this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Local {
    pub pid: u32,
    pub name: String,
    /// Its command line, the program first.
    pub command: Vec<String>,
    /// Its program, when it can be read.
    pub exe: Option<PathBuf>,
    pub kind: Kind,
}

/// What to attach to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Attach {
    /// A process of this machine.
    Process(Local),
    /// The inspector of a Node.js, by its port on this machine.
    Inspector(u16),
}

impl Attach {
    /// The title of the session.
    pub fn title(&self) -> String {
        match self {
            Self::Process(local) => format!("{} ({})", local.name, local.pid),
            Self::Inspector(port) => format!("Node.js :{port}"),
        }
    }
}

/// The processes of this machine but this one, by name.
pub fn processes() -> Vec<Local> {
    let Ok(mut system) = System::new() else {
        return Vec::new();
    };
    let kind = ProcessRefreshKind::nothing()
        .with_cmd(UpdateKind::OnlyIfNotSet)
        .with_exe(UpdateKind::OnlyIfNotSet);
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
    let me = std::process::id();
    let mut all: Vec<Local> = (system.processes().iter())
        .filter(|(pid, _)| pid.as_u32() != me && pid.as_u32() != 0)
        .map(|(pid, process)| {
            let name = process.name().to_string_lossy().into_owned();
            let command: Vec<String> = (process.cmd().iter())
                .map(|word| word.to_string_lossy().into_owned())
                .collect();
            Local {
                pid: pid.as_u32(),
                kind: kind_of(&name),
                name,
                command,
                exe: process.exe().map(Path::to_path_buf),
            }
        })
        .collect();
    all.sort_by_key(|a| (a.name.to_lowercase(), a.pid));
    all
}

/// What runs in a process, by the name of its program.
pub fn kind_of(name: &str) -> Kind {
    let name = name.to_lowercase();
    let stem = name.strip_suffix(".exe").unwrap_or(&name);
    if matches!(stem, "node" | "nodejs" | "bun") {
        Kind::Node
    } else if stem.starts_with("python") || stem == "pythonw" || stem == "py" {
        Kind::Python
    } else {
        Kind::Native
    }
}

/// The port of the inspector of a Node.js, from its command line: the one of its `--inspect`
/// option (`--inspect=9230`, `--inspect-brk=0.0.0.0:9230`, `--inspect-port=9230`), else 9229.
pub fn inspector_port(command: &[String]) -> u16 {
    (command.iter())
        .filter(|word| word.starts_with("--inspect"))
        .filter_map(|word| word.split_once('='))
        .filter_map(|(_, value)| {
            let port = value.rsplit_once(':').map_or(value, |(_, port)| port);
            port.parse().ok()
        })
        .find(|&port| port != 0)
        .unwrap_or(INSPECTOR_PORT)
}

/// The `attach` request of codelldb for a process.
pub fn native_arguments(title: &str, pid: u32) -> Value {
    json!({
        "type": "lldb",
        "request": "attach",
        "name": title,
        "pid": pid,
        "sourceLanguages": ["rust"],
    })
}

/// The `attach` request of debugpy for a process.
pub fn python_arguments(title: &str, pid: u32) -> Value {
    json!({
        "type": "debugpy",
        "request": "attach",
        "name": title,
        "processId": pid,
        "justMyCode": true,
    })
}

/// The `attach` request of js-debug for an inspector of this machine.
pub fn node_arguments(title: &str, port: u16, root: &Path) -> Value {
    json!({
        "type": "pwa-node",
        "request": "attach",
        "name": title,
        "address": "127.0.0.1",
        "port": port,
        "__workspaceFolder": text(root),
        "continueOnAttach": true,
        "sourceMaps": true,
        "resolveSourceMapLocations": ["**", "!**/node_modules/**"],
        "skipFiles": ["<node_internals>/**"],
    })
}

/// Gets the adapter that attaches to `what` (installing it the first time) and says what to ask
/// it. Slow: called on a thread of the session. The error is a message for the user.
pub fn prepare(what: &Attach, root: &Path, progress: &dyn Fn(String)) -> Result<Adapter, String> {
    let title = what.title();
    match what {
        Attach::Process(local) => match local.kind {
            Kind::Native => native(&title, local.pid, root, progress),
            Kind::Python => python(&title, local, root, progress),
            Kind::Node => {
                let node = node::node_program(root)?;
                open_inspector(&node, local.pid)?;
                let port = inspector_port(&local.command);
                js_debug(&title, port, root, node, progress)
            }
        },
        Attach::Inspector(port) => {
            let node = node::node_program(root)?;
            js_debug(&title, *port, root, node, progress)
        }
    }
}

fn native(
    title: &str,
    pid: u32,
    root: &Path,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    let adapter = install::codelldb(progress)?;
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
        cwd: root.to_path_buf(),
        env: super::environment(root),
        connection: Connection::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        attach: true,
        arguments: native_arguments(title, pid),
        companion: None,
    })
}

fn python(
    title: &str,
    local: &Local,
    root: &Path,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    // The Python of the program itself, which debugpy has to match to get into it.
    let own = (local.exe.clone()).filter(|exe| {
        (exe.file_name()).is_some_and(|name| kind_of(&name.to_string_lossy()) == Kind::Python)
    });
    let interpreter = match own {
        Some(exe) => exe,
        None => python::project_python(root, root)?,
    };
    let env = python::adapter_env(&interpreter, root, progress)?;
    Ok(Adapter {
        id: "debugpy",
        arguments: python_arguments(title, local.pid),
        program: Some(interpreter),
        args: vec!["-m".into(), "debugpy.adapter".into()],
        cwd: root.to_path_buf(),
        env,
        connection: Connection::Stdio,
        attach: true,
        companion: None,
    })
}

fn js_debug(
    title: &str,
    port: u16,
    root: &Path,
    node: PathBuf,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    let server = install::js_debug(progress)?;
    let listen = super::free_port()?;
    let host = "127.0.0.1";
    Ok(Adapter {
        id: "pwa-node",
        arguments: node_arguments(title, port, root),
        program: Some(node),
        args: vec![text(&server), listen.to_string(), host.into()],
        cwd: root.to_path_buf(),
        env: super::environment(root),
        connection: Connection::Tcp {
            host: host.into(),
            port: listen,
        },
        attach: true,
        companion: None,
    })
}

/// Asks a Node.js to open its inspector, as VS Code does: a signal on Unix, a call of the
/// process on Windows, both through `process._debugProcess`.
fn open_inspector(node: &Path, pid: u32) -> Result<(), String> {
    let output = super::hidden(node)
        .args(["-e", &format!("process._debugProcess({pid})")])
        .stdin(Stdio::null())
        .output()
        .map_err(|error| error.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stderr);
    let line = (said.lines())
        .find(|l| l.contains("Error"))
        .unwrap_or(said.trim());
    Err(trf!(
        "debugging.adapters.no_inspector",
        pid = pid,
        error = line.trim()
    ))
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/attach_tests.rs"]
mod tests;
