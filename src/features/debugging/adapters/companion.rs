//! A program that runs beside the debugged one for the whole session: the `dotnet test` whose
//! test host waits for netcoredbg, the build of Gradle or Maven whose test JVM waits for
//! java-debug. It is started first, and what it writes is read until it says where to attach;
//! the session then shows the rest of its output, ends with it, and ends it with its processes.

use crate::features::debugging::session::process::{self, Process};
use std::{
    fmt,
    path::Path,
    process::Stdio,
    sync::{
        Arc, Mutex,
        mpsc::{self, Receiver},
    },
};

/// What the session takes of a companion once the adapter is reached.
pub struct Parts {
    /// Dropped, it ends the program and the processes it started.
    pub process: Process,
    /// The lines it wrote before it said where to attach.
    pub earlier: Vec<String>,
    /// The lines it writes next; the channel closes when it ends.
    pub lines: Receiver<String>,
}

/// A companion, shared by the copies of the adapter it belongs to: the first to take it has it.
#[derive(Clone)]
pub struct Companion(Arc<Mutex<Option<Parts>>>);

impl Companion {
    pub fn take(&self) -> Option<Parts> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take()
    }
}

impl PartialEq for Companion {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl fmt::Debug for Companion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Companion")
    }
}

/// The last lines of an output, for a message.
pub fn last_lines(lines: &[String], count: usize) -> String {
    let lines: Vec<&str> = (lines.iter())
        .map(|l| l.trim_end())
        .filter(|l| !l.trim().is_empty())
        .collect();
    lines[lines.len().saturating_sub(count)..].join("\n")
}

/// Starts `program` in `dir` and reads what it writes until `found` reads a line; gives what was
/// read and the companion. `ended` is the error when the program ends first, with its last lines.
pub fn start<T>(
    program: &Path,
    args: &[String],
    dir: &Path,
    env: &[(String, String)],
    progress: &dyn Fn(String),
    found: impl Fn(&str) -> Option<T>,
    ended: impl Fn(String) -> String,
) -> Result<(T, Companion), String> {
    let search = (env.iter())
        .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
        .map(|(_, value)| value.as_str());
    let mut command = process::command(program, search);
    command
        .args(args)
        .current_dir(crate::project::simplify(dir))
        .envs(env.iter().map(|(name, value)| (name, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command.spawn().map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => {
            trf!("testing.program_not_found", program = program.display())
        }
        _ => trf!(
            "debugging.session.cannot_start",
            program = program.display(),
            error = error
        ),
    })?;
    let (sender, lines) = mpsc::channel();
    if let Some(stdout) = child.stdout.take() {
        let sender = sender.clone();
        process::lines(stdout, move |line| {
            let _ = sender.send(line);
        });
    }
    if let Some(stderr) = child.stderr.take() {
        process::lines(stderr, move |line| {
            let _ = sender.send(line);
        });
    }
    let process = Process::new(child);
    let mut earlier = Vec::new();
    // The channel closes once both streams ended: the program is over.
    while let Ok(line) = lines.recv() {
        let shown = line.trim();
        if !shown.is_empty() {
            progress(shown.to_string());
        }
        let value = found(&line);
        earlier.push(line);
        if let Some(value) = value {
            let parts = Parts {
                process,
                earlier,
                lines,
            };
            return Ok((value, Companion(Arc::new(Mutex::new(Some(parts))))));
        }
    }
    Err(ended(last_lines(&earlier, 15)))
}
