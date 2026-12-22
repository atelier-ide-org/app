//! The debug adapters: the programs that speak the Debug Adapter Protocol for a language
//! (codelldb for Rust and C/C++, js-debug for Node.js, debugpy for Python, java-debug for Java
//! and Kotlin, Delve for Go, netcoredbg for C#), how the IDE gets them, and what each is asked to
//! debug.

pub mod attach;
mod command;
pub mod companion;
mod csharp;
mod go;
pub(crate) mod install;
pub mod java;
mod kotlin;
mod native;
mod node;
mod python;
mod rust;

use serde_json::Value;
use std::{
    net::TcpListener,
    path::{Path, PathBuf},
    process::Command,
};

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
    /// What runs beside the program for the session (the `dotnet test` of a test host).
    pub companion: Option<companion::Companion>,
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

/// A language this module debugs itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Language {
    Rust,
    Node,
    Python,
    Go,
    /// C and C++, built first.
    Native,
    CSharp,
    Kotlin,
}

/// The language of the program a command starts with (`cargo`, `npm`, `python3`…).
fn language_of_program(name: &str) -> Option<Language> {
    if name == "cargo" {
        Some(Language::Rust)
    } else if node::is_program(name) {
        Some(Language::Node)
    } else if python::is_program(name) {
        Some(Language::Python)
    } else if go::is_program(name) {
        Some(Language::Go)
    } else if csharp::is_program(name) {
        Some(Language::CSharp)
    } else {
        None
    }
}

/// The language a file is debugged as.
fn language_of_file(file: &Path) -> Option<Language> {
    let extension = file.extension()?.to_string_lossy().to_lowercase();
    match extension.as_str() {
        "rs" => Some(Language::Rust),
        "js" | "mjs" | "cjs" | "ts" | "mts" | "cts" | "tsx" => Some(Language::Node),
        "py" => Some(Language::Python),
        "go" => Some(Language::Go),
        "c" | "cpp" | "cc" | "cxx" => Some(Language::Native),
        "cs" => Some(Language::CSharp),
        "kt" => Some(Language::Kotlin),
        _ => None,
    }
}

/// Whether something of `target` can be debugged, told at once: no process, no network.
pub fn supports(target: &Target) -> bool {
    let own = match (&target.config, &target.file) {
        (Some(config), _) => command::parse(&config.command).is_ok_and(|line| {
            match language_of_program(&line.program()) {
                Some(Language::Rust) => rust::parse(&line.words).is_ok(),
                Some(Language::Node) => node::parse(&line.words).is_ok(),
                Some(Language::Python) => python::parse(&line.words).is_ok(),
                Some(Language::Go) => go::parse(&line.words).is_ok(),
                Some(Language::CSharp) => {
                    csharp::parse(&line.words).is_ok() || csharp::is_test(&line.words)
                }
                Some(Language::Native | Language::Kotlin) => false,
                None => native_program(target, config, &line).is_some(),
            }
        }),
        (None, Some(file)) => language_of_file(file).is_some(),
        (None, None) => false,
    };
    own || java::supports(target)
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

/// Whether the program debugged writes to the standard output and error of the process of the
/// adapter instead of coming as `output` events: codelldb on Windows gives its own to the
/// program. The session shows what that process writes as the output of the program.
pub fn output_on_stdio(adapter: &Adapter) -> bool {
    cfg!(windows) && adapter.id == "codelldb"
}

/// Gets the adapter of the language of `target` (installing it the first time), builds the
/// program when it has to be, and says what to ask the adapter. Slow: called on a thread of the
/// session. `progress` is told what is going on, in the language of the interface. The error is
/// a message for the user.
pub fn prepare(target: &Target, progress: &dyn Fn(String)) -> Result<Adapter, String> {
    if crate::wsl::parse(&target.root).is_some() {
        return Err(tr!("debugging.adapters.wsl").into());
    }
    match (&target.config, &target.file) {
        (Some(config), _) => {
            let line = command::parse(&config.command);
            let language = (line.as_ref().ok()).and_then(|l| language_of_program(&l.program()));
            let Some(language) = language else {
                if java::supports(target) {
                    return java::prepare(target, progress);
                }
                let line = line?;
                let Some(program) = native_program(target, config, &line) else {
                    return Err(unsupported(&line.words));
                };
                let start = Start {
                    title: title(target),
                    root: &target.root,
                    dir: line_dir(&target.root, config, &line),
                    env: line.env.clone(),
                    progress,
                };
                return native::prepare(&start, program, &line.words[1..]);
            };
            let line = line?;
            let start = Start {
                title: title(target),
                root: &target.root,
                dir: match &line.dir {
                    Some(dir) => folder(&target.root, &config.dir).join(dir),
                    None => folder(&target.root, &config.dir),
                },
                env: line.env,
                progress,
            };
            match language {
                Language::Rust => rust::prepare(&start, rust::parse(&line.words)?),
                Language::Node => node::prepare(&start, node::parse(&line.words)?),
                Language::Python => python::prepare(&start, python::parse(&line.words)?),
                Language::Go => go::prepare(&start, go::parse(&line.words)?),
                Language::CSharp if csharp::is_test(&line.words) => {
                    csharp::prepare_test_command(&start, &line.words)
                }
                Language::CSharp => csharp::prepare_command(start, csharp::parse(&line.words)?),
                Language::Native | Language::Kotlin => Err(unsupported(&line.words)),
            }
        }
        (None, Some(file)) => {
            let Some(language) = language_of_file(file) else {
                if java::supports(target) {
                    return java::prepare(target, progress);
                }
                return Err(trf!(
                    "debugging.adapters.unsupported_file",
                    file = title(target)
                ));
            };
            let start = Start {
                title: title(target),
                root: &target.root,
                dir: target.root.clone(),
                env: Vec::new(),
                progress,
            };
            match language {
                Language::Rust => rust::prepare_file(start, file),
                Language::Node => node::prepare_file(start, file),
                Language::Python => python::prepare_file(start, file),
                Language::Go => go::prepare_file(start, file),
                Language::Native => native::prepare_file(start, file),
                Language::CSharp => csharp::prepare_file(start, file, target.line),
                Language::Kotlin => kotlin::prepare_file(target, file, progress),
            }
        }
        (None, None) => Err(tr!("debugging.adapters.nothing").into()),
    }
}

/// The tests of a file to debug: the one at the 0-based `line` of the caret, else the classes
/// of the file (its tests when they are in none). `language` as `project::language` names it.
fn test_picks(
    file: &Path,
    language: &str,
    text: &str,
    line: Option<usize>,
) -> Vec<crate::features::testing::command::Pick> {
    use crate::features::testing::{
        command::Pick,
        targets::{self, Kind},
    };
    let found = targets::find(file, language, text);
    let pick = |target: &targets::Target| Pick {
        file: file.to_path_buf(),
        path: target.path.clone(),
        suite: target.kind == Kind::Suite,
        many: target.many,
        id: None,
    };
    let at_caret = line
        .and_then(|line| found.iter().rfind(|t| t.line <= line))
        .filter(|t| t.kind != Kind::Main);
    if let Some(target) = at_caret {
        return vec![pick(target)];
    }
    let classes: Vec<_> = (found.iter())
        .filter(|t| t.kind == Kind::Suite && t.path.len() == 1)
        .map(pick)
        .collect();
    if !classes.is_empty() {
        return classes;
    }
    (found.iter())
        .filter(|t| t.kind == Kind::Test)
        .map(pick)
        .collect()
}

/// The command a test plan runs, with the variables of the project for the program.
fn test_env(plan: &crate::features::testing::command::Plan, root: &Path) -> Vec<(String, String)> {
    let mut env = environment(root);
    for (name, value) in &plan.env {
        env.retain(|(known, _)| !known.eq_ignore_ascii_case(name));
        env.push((name.clone(), value.to_string_lossy().into_owned()));
    }
    env
}

/// The sources the adapter is given the breakpoints of `path` as, each with the indices of the
/// breakpoints of `lines` (0-based) it holds. java-debug finds the class of a line by reading
/// the file as Java: the breakpoints of a Kotlin file go to Java files the IDE writes, where
/// each line is in a class of the name the Kotlin compiler gives the code of that line
/// (see [`kotlin::breakpoint_sources`]). The others are given as they are.
pub fn breakpoint_sources(
    adapter: &str,
    path: &Path,
    lines: &[usize],
) -> Vec<(PathBuf, Vec<usize>)> {
    let kotlin = (path.extension()).is_some_and(|e| e.eq_ignore_ascii_case("kt"));
    if adapter == "java"
        && kotlin
        && let Some(sources) = kotlin::breakpoint_sources(path, lines)
    {
        return sources;
    }
    vec![(path.to_path_buf(), (0..lines.len()).collect())]
}

/// The folder a command of a configuration runs in.
fn line_dir(root: &Path, config: &Config, line: &command::Line) -> PathBuf {
    match &line.dir {
        Some(dir) => folder(root, &config.dir).join(dir),
        None => folder(root, &config.dir),
    }
}

/// The program of C or C++ a configuration starts, debugged with codelldb.
fn native_program(target: &Target, config: &Config, line: &command::Line) -> Option<PathBuf> {
    let program = line.words.first()?;
    native::executable(program, &line_dir(&target.root, config, line))
}

/// What a language is given to prepare its adapter.
struct Start<'a> {
    title: String,
    root: &'a Path,
    /// The folder the program runs in.
    dir: PathBuf,
    /// The variables the command sets for the program.
    env: Vec<(String, String)>,
    progress: &'a dyn Fn(String),
}

impl Start<'_> {
    /// The variables of the command, as a `launch` request takes them.
    fn env(&self) -> Value {
        Value::Object(
            (self.env.iter())
                .map(|(name, value)| (name.clone(), Value::String(value.clone())))
                .collect(),
        )
    }
}

/// The error of a command that is not one this module debugs: it names those it does.
fn unsupported(words: &[String]) -> String {
    trf!(
        "debugging.adapters.unsupported_command",
        command = words.join(" ")
    )
}

/// The folder a configuration runs in.
fn folder(root: &Path, dir: &str) -> PathBuf {
    let dir = dir.trim().trim_matches(['/', '\\']);
    if dir.is_empty() {
        root.to_path_buf()
    } else {
        root.join(dir)
    }
}

/// `path` and the folders above it, up to the root of the project.
fn up<'a>(path: &'a Path, root: &'a Path) -> impl Iterator<Item = &'a Path> {
    path.ancestors().take_while(move |d| d.starts_with(root))
}

/// A path as an adapter is given it.
fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// The environment of the terminals of the project: its runtimes and its virtual environment
/// first on the PATH. The adapter gets it, and the program it starts with it.
fn environment(root: &Path) -> Vec<(String, String)> {
    crate::plugins::builtins::runtimes::install::environment(root)
        .into_iter()
        .map(|(name, value)| (name, value.to_string_lossy().into_owned()))
        .collect()
}

/// A program of the PATH, with the extensions Windows starts.
fn on_path(name: &str) -> Option<PathBuf> {
    let extensions: &[&str] = if cfg!(windows) {
        &[".exe", ".cmd", ".bat"]
    } else {
        &[""]
    };
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .flat_map(|dir| {
            extensions
                .iter()
                .map(move |e| dir.join(format!("{name}{e}")))
        })
        // The aliases of the Microsoft Store are links `is_file` cannot follow.
        .find(|p| p.is_file() || (cfg!(windows) && p.symlink_metadata().is_ok_and(|m| !m.is_dir())))
}

/// A port of this machine nothing listens on, for an adapter to take.
fn free_port() -> Result<u16, String> {
    TcpListener::bind(("127.0.0.1", 0))
        .and_then(|listener| listener.local_addr())
        .map(|address| address.port())
        .map_err(|e| e.to_string())
}

/// A program without the console window Windows would open for it.
fn hidden(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/mod_tests.rs"]
mod tests;
