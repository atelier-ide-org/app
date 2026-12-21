//! The processes of a session: the adapter, and the programs it asks the IDE to start. Each is
//! ended with those it started.

use std::{
    io::{BufRead, BufReader, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

/// A process the session started. Dropping it ends it.
pub struct Process {
    child: Child,
}

impl Process {
    pub fn new(child: Child) -> Self {
        Self { child }
    }

    pub fn id(&self) -> u32 {
        self.child.id()
    }

    pub fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    /// Ends the process and those it started, at once.
    pub fn end(&mut self) {
        // Once it ended, its number may be the one of another program: not to be killed.
        if self.running() {
            kill_tree(self.child.id());
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }

    /// The exit code of the process, once it ended by itself; it is given `grace` to end. None
    /// while it runs, or when it was ended by a signal.
    pub fn exit_code(&mut self, grace: Duration) -> Option<i64> {
        let until = Instant::now() + grace;
        loop {
            match self.child.try_wait() {
                Ok(Some(status)) => return status.code().map(i64::from),
                Ok(None) if Instant::now() < until => thread::sleep(Duration::from_millis(10)),
                _ => return None,
            }
        }
    }

    /// Lets the process end by itself for a while, then ends it.
    pub fn leave(&mut self, grace: Duration) {
        let until = Instant::now() + grace;
        while self.running() && Instant::now() < until {
            thread::sleep(Duration::from_millis(10));
        }
        self.end();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.end();
    }
}

/// A command for `program`, without the console window Windows would open for it, and in a group
/// of its own, to be ended with what it starts. `search` is the PATH the program is looked for
/// on, when it is not the one of the IDE.
pub fn command(program: &Path, search: Option<&str>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(resolve(program, search));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    command
}

/// Windows looks for a program on the PATH of the IDE, not on the one given to the program.
fn resolve(program: &Path, search: Option<&str>) -> PathBuf {
    let Some(search) = search.filter(|_| cfg!(windows) && program.components().count() == 1) else {
        return program.to_path_buf();
    };
    let names: Vec<PathBuf> = if program.extension().is_some() {
        vec![program.to_path_buf()]
    } else {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|extension| program.with_extension(extension))
            .collect()
    };
    std::env::split_paths(search)
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|path| path.is_file())
        .unwrap_or_else(|| program.to_path_buf())
}

fn kill_tree(pid: u32) {
    let mut killer = if cfg!(windows) {
        let mut killer = command(Path::new("taskkill"), None);
        killer.args(["/PID", &pid.to_string(), "/T", "/F"]);
        killer
    } else {
        // The group made in `command`.
        let mut killer = Command::new("kill");
        killer.args(["-KILL", "--", &format!("-{pid}")]);
        killer
    };
    let _ = killer
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Tells what a program writes, as it comes, on a thread that ends with the stream.
pub fn pump(mut reader: impl Read + Send + 'static, tell: impl Fn(String) + Send + 'static) {
    thread::spawn(move || {
        let mut pending = Vec::new();
        let mut buffer = [0; 4096];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(count) => pending.extend_from_slice(&buffer[..count]),
            }
            let text = decode(&mut pending);
            if !text.is_empty() {
                tell(text);
            }
        }
        if !pending.is_empty() {
            tell(String::from_utf8_lossy(&pending).into_owned());
        }
    });
}

/// The text of the bytes read so far; a character cut by the end of a read stays for the next.
pub fn decode(pending: &mut Vec<u8>) -> String {
    let mut text = String::new();
    loop {
        match std::str::from_utf8(pending) {
            Ok(valid) => {
                text.push_str(valid);
                pending.clear();
                return text;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                text.push_str(&String::from_utf8_lossy(&pending[..valid]));
                match error.error_len() {
                    Some(bad) => {
                        text.push(char::REPLACEMENT_CHARACTER);
                        pending.drain(..valid + bad);
                    }
                    None => {
                        pending.drain(..valid);
                        return text;
                    }
                }
            }
        }
    }
}

/// Tells the lines a program writes, on a thread that ends with the stream.
pub fn lines(reader: impl Read + Send + 'static, tell: impl Fn(String) + Send + 'static) {
    thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
            tell(String::from_utf8_lossy(&line).trim_end().to_string());
            line.clear();
        }
    });
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/session/process_tests.rs"]
mod tests;
