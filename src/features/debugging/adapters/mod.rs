//! The debug adapters: the programs that speak the Debug Adapter Protocol for a language
//! (codelldb for Rust, js-debug for Node.js, debugpy for Python, java-debug for Java), how the
//! IDE gets them, and what each is asked to debug.

pub mod java;

use serde_json::Value;
use std::path::PathBuf;

/// How the adapter is spoken to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Connection {
    /// Over the standard input and output of its process.
    Stdio,
    /// Over a socket the adapter listens on.
    Tcp { host: String, port: u16 },
}

/// An adapter ready to be started, and what to ask it.
#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    /// The `adapterID` of the `initialize` request: `codelldb`, `pwa-node`, `debugpy`, `java`.
    pub id: &'static str,
    /// The process to start; none when the adapter already listens (java-debug, inside jdtls).
    pub program: Option<PathBuf>,
    pub args: Vec<String>,
    /// The folder the adapter starts in.
    pub cwd: PathBuf,
    /// Variables added to the environment of the adapter.
    pub env: Vec<(String, String)>,
    pub connection: Connection,
    /// The program is already running: `attach` is asked instead of `launch`.
    pub attach: bool,
    /// The arguments of the `launch` (or `attach`) request, as the adapter wants them.
    pub arguments: Value,
}

/// A run configuration, as the run widget keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    pub name: String,
    /// What Run types in the terminal (`cargo run --bin demo`, `node server.js`, `npm start`…).
    pub command: String,
    /// The folder it runs in, relative to the project; empty for the project.
    pub dir: String,
}

/// What the user asked to debug: a run configuration, else the active file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// The folder of the project, simplified (`project::simplify`).
    pub root: PathBuf,
    pub config: Option<Config>,
    /// The active file, simplified.
    pub file: Option<PathBuf>,
    /// The 0-based line of the caret in it.
    pub line: Option<usize>,
}

/// Whether something of `target` can be debugged, told at once: no process, no network.
pub fn supports(_target: &Target) -> bool {
    false
}

/// A short name of what `target` debugs, for the title of the session.
pub fn title(target: &Target) -> String {
    match (&target.config, &target.file) {
        (Some(config), _) => config.name.clone(),
        (None, Some(file)) => (file.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        (None, None) => String::new(),
    }
}

/// Gets the adapter of the language of `target` (installing it the first time), builds the
/// program when it has to be, and says what to ask the adapter. Slow: called on a thread of the
/// session. `progress` is told what is going on, in the language of the interface. The error is
/// a message for the user.
pub fn prepare(_target: &Target, _progress: &dyn Fn(String)) -> Result<Adapter, String> {
    Err(String::new())
}
