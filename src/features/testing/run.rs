//! A run of the tests, in the background: the command is made, started, read line by line and
//! its report is read at the end. The interface takes the events of [`Run::events`] each frame.

use super::{
    command::{self, Live, Plan, Report, Request},
    report::{self, Case, Flavor, Status, Told},
};
use std::{
    io::{BufRead, BufReader, PipeReader},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender, TryRecvError},
    },
    time::{Duration, Instant, SystemTime},
};

#[derive(Debug)]
pub enum Event {
    /// The folder of the run, to find the files its output names.
    Started(PathBuf),
    Line(String),
    /// This many more tests will run.
    Total(usize),
    Cases(Vec<Case>),
    /// The exit code; none when it was killed.
    Ended(Option<i32>),
    /// The runner could not be started, or its report read.
    Failed(String),
    /// The coverage report of a run with coverage, once it ended.
    Coverage(crate::features::coverage::Spec),
}

/// A run in progress. Dropping it stops it.
pub struct Run {
    events: Receiver<Event>,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<u32>>>,
}

impl Run {
    pub fn start(request: Request, wake: impl Fn() + Send + 'static) -> Self {
        let (tx, events) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let child = Arc::new(Mutex::new(None));
        let (stopped, running) = (stop.clone(), child.clone());
        std::thread::spawn(move || {
            let _task = crate::tasks::start(trf!("testing.task", name = request.title));
            let send = |event| {
                let _ = tx.send(event);
                wake();
            };
            if let Err(error) = run(&request, &stopped, &running, &send) {
                send(Event::Failed(error));
            }
        });
        Self {
            events,
            stop,
            child,
        }
    }

    /// The next event; an error once the run is over and all of them were read.
    pub fn next(&self) -> Result<Event, TryRecvError> {
        self.events.try_recv()
    }

    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(pid) = self.child.lock().unwrap_or_else(|e| e.into_inner()).take() {
            kill(pid);
        }
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        self.stop();
    }
}

/// A program without the console window Windows would open for it.
fn hidden(program: &str) -> Command {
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

/// Ends a process and those it started: a runner starts the tests in processes of their own.
fn kill(pid: u32) {
    let mut command = if cfg!(windows) {
        let mut c = hidden("taskkill");
        c.args(["/PID", &pid.to_string(), "/T", "/F"]);
        c
    } else {
        // The group made in `spawn`.
        let mut c = hidden("kill");
        c.args(["-TERM", "--", &format!("-{pid}")]);
        c
    };
    let _ = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Starts the command, its two outputs in one pipe: they keep their order, and `cargo test`
/// says on one which tests run and on the other how they end.
fn spawn(plan: &Plan) -> Result<(Child, PipeReader), String> {
    let dir = &plan.places.dir;
    let plain = [
        ("NO_COLOR", "1"),
        ("FORCE_COLOR", "0"),
        ("CARGO_TERM_COLOR", "never"),
        ("PYTHONUNBUFFERED", "1"),
        ("PYTHONIOENCODING", "utf-8"),
    ];
    let mut command;
    if let Some(wsl) = crate::wsl::parse(dir) {
        // Through the shell of the user: the tools are on the PATH it makes.
        let mut line = String::from("env ");
        for (key, value) in plain {
            line.push_str(&format!("{key}={value} "));
        }
        line.push_str(&crate::wsl::shell_command(&plan.program, &plan.args));
        command = hidden("wsl.exe");
        command
            .args(["-d", &wsl.distro, "--cd", &wsl.linux, "--exec"])
            .args(["bash", "-lic", &line])
            .current_dir(std::env::temp_dir());
    } else {
        command = hidden(&plan.program);
        command
            .args(&plan.args)
            .current_dir(dir)
            .envs(plain)
            .envs(plan.env.iter().map(|(k, v)| (k, v)));
        // Windows looks for the program on the PATH of the IDE, not on the one given here.
        if let Some(program) = resolved(plan) {
            command = with_program(command, &program);
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let (reader, writer) = std::io::pipe().map_err(|e| e.to_string())?;
    let other = writer.try_clone().map_err(|e| e.to_string())?;
    command.stdin(Stdio::null()).stdout(writer).stderr(other);
    let child = command.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            trf!("testing.program_not_found", program = plan.program)
        } else {
            format!("{}: {e}", plan.program)
        }
    })?;
    // `command` goes here with its ends of the pipe: the reader ends with the programs.
    Ok((child, reader))
}

/// The program in the runtimes of the project (`.atelier/runtimes`), when its PATH has it.
fn resolved(plan: &Plan) -> Option<PathBuf> {
    if !cfg!(windows) || plan.program.contains(['/', '\\']) {
        return None;
    }
    let (_, paths) = plan.env.iter().find(|(key, _)| key == "PATH")?;
    std::env::split_paths(paths)
        .map(|d| d.join(format!("{}.exe", plan.program)))
        .find(|p| p.is_file())
}

/// The same command with another program.
fn with_program(command: Command, program: &Path) -> Command {
    let mut other = hidden(&program.to_string_lossy());
    other.args(command.get_args());
    if let Some(dir) = command.get_current_dir() {
        other.current_dir(dir);
    }
    for (key, value) in command.get_envs() {
        if let Some(value) = value {
            other.env(key, value);
        }
    }
    other
}

fn read(reader: PipeReader, tx: Sender<String>) {
    let mut reader = BufReader::new(reader);
    let mut line = Vec::new();
    while reader.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = report::plain(&String::from_utf8_lossy(&line));
        if tx.send(text.trim_end_matches('\n').to_string()).is_err() {
            return;
        }
        line.clear();
    }
}

fn run(
    request: &Request,
    stop: &AtomicBool,
    running: &Mutex<Option<u32>>,
    send: &dyn Fn(Event),
) -> Result<(), String> {
    let plan = command::plan(request)?;
    if stop.load(Ordering::Relaxed) {
        send(Event::Ended(None));
        return Ok(());
    }
    send(Event::Started(plan.places.dir.clone()));
    // The build first (C and C++): the tests run once it went well.
    for (program, args) in &plan.before {
        let step = Plan {
            program: program.clone(),
            args: args.clone(),
            before: Vec::new(),
            ..plan.clone()
        };
        send(Event::Line(step.shown()));
        let code = run_step(&step, stop, running, send)?;
        if stop.load(Ordering::Relaxed) {
            send(Event::Ended(None));
            return Ok(());
        }
        if code != Some(0) {
            send(Event::Ended(code));
            return Ok(());
        }
    }
    send(Event::Line(plan.shown()));
    send(Event::Line(String::new()));
    // A report older than the run is the one of another run. Some file systems keep seconds.
    let since = SystemTime::now() - Duration::from_secs(2);
    let (mut child, reader) = spawn(&plan)?;
    *running.lock().unwrap_or_else(|e| e.into_inner()) = Some(child.id());
    // Stopped while it was starting.
    if stop.load(Ordering::Relaxed) {
        kill(child.id());
    }
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || read(reader, tx));
    let mut cargo = match &plan.live {
        Live::Cargo { modules, several } => Some(report::Cargo::new(modules.clone(), *several)),
        _ => None,
    };
    let pytest = matches!(plan.live, Live::Pytest);
    let mut go = match &plan.live {
        Live::GoTest { module, path } => Some(report::GoTest::new(module.clone(), path.clone())),
        _ => None,
    };
    let mut take = |line: String| {
        if let Some(go) = &mut go {
            let told = go.line(&line);
            if let Some(case) = told.case {
                send(Event::Cases(vec![case]));
            }
            if let Some(shown) = told.shown {
                send(Event::Line(shown));
            }
            return;
        }
        if let Some(cargo) = &mut cargo {
            match cargo.line(&line) {
                Some(Told::Total(count)) => send(Event::Total(count)),
                Some(Told::Case(case)) => send(Event::Cases(vec![case])),
                None => {}
            }
        } else if pytest && let Some(case) = report::pytest_line(&line, &plan.places) {
            send(Event::Cases(vec![case]));
        }
        send(Event::Line(line));
    };
    // A program left behind (the daemon of Gradle) keeps the pipe open: the run ends with its
    // own process, once nothing more comes.
    let mut ended: Option<(Option<i32>, Instant)> = None;
    loop {
        match lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => take(line),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => match &ended {
                Some((_, at)) if at.elapsed() > Duration::from_millis(400) => break,
                Some(_) => {}
                None => {
                    if let Ok(Some(status)) = child.try_wait() {
                        ended = Some((status.code(), Instant::now()));
                    }
                }
            },
        }
    }
    let code = match ended {
        Some((code, _)) => code,
        None => child.wait().ok().and_then(|s| s.code()),
    };
    // Its number may be given to another program from now on: it is not to be killed.
    running.lock().unwrap_or_else(|e| e.into_inner()).take();
    let stopped = stop.load(Ordering::Relaxed);
    let cases = finish(&plan, request, since);
    match cases {
        Ok(cases) => send(Event::Cases(cases)),
        // Without a report, the output tells why: the code did not compile, pytest is not
        // installed. A run that went well and left none is worth a word.
        Err(error) if code == Some(0) => send(Event::Line(error)),
        Err(_) => {}
    }
    if let Some(spec) = plan.coverage.clone().filter(|_| !stopped) {
        send(Event::Coverage(spec));
    }
    send(Event::Ended(code.filter(|_| !stopped)));
    Ok(())
}

/// Runs a step before the tests, its output shown as it comes. Its exit code; none when it was
/// killed.
fn run_step(
    plan: &Plan,
    stop: &AtomicBool,
    running: &Mutex<Option<u32>>,
    send: &dyn Fn(Event),
) -> Result<Option<i32>, String> {
    let (mut child, reader) = spawn(plan)?;
    *running.lock().unwrap_or_else(|e| e.into_inner()) = Some(child.id());
    if stop.load(Ordering::Relaxed) {
        kill(child.id());
    }
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || read(reader, tx));
    // A program left behind (the nodes of MSBuild) keeps the pipe open: the step ends with its
    // own process, once nothing more comes.
    let mut ended: Option<(Option<i32>, Instant)> = None;
    loop {
        match lines.recv_timeout(Duration::from_millis(50)) {
            Ok(line) => send(Event::Line(line)),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => match &ended {
                Some((_, at)) if at.elapsed() > Duration::from_millis(400) => break,
                Some(_) => {}
                None => {
                    if let Ok(Some(status)) = child.try_wait() {
                        ended = Some((status.code(), Instant::now()));
                    }
                }
            },
        }
    }
    let code = match ended {
        Some((code, _)) => code,
        None => child.wait().ok().and_then(|s| s.code()),
    };
    running.lock().unwrap_or_else(|e| e.into_inner()).take();
    Ok(code)
}

/// The cases of the reports the run wrote.
fn finish(plan: &Plan, request: &Request, since: SystemTime) -> Result<Vec<Case>, String> {
    let text = |path: &Path| {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()));
        let _ = std::fs::remove_file(path);
        text
    };
    let mut cases = match &plan.report {
        Report::None => Vec::new(),
        Report::Jest(path) => report::jest(&text(path)?, &plan.places)?,
        Report::Junit(path, flavor) => {
            report::junit(&text(path)?, *flavor, &plan.places, plan.only.as_deref())?
        }
        Report::Folders(folders) => {
            let mut all = Vec::new();
            for folder in folders {
                all.extend(java_reports(folder, plan, since));
            }
            all
        }
        Report::Trx(path) => {
            let mut cases = report::trx(&text(path)?)?;
            let mut sources: std::collections::HashMap<String, Option<PathBuf>> =
                std::collections::HashMap::new();
            for case in &mut cases {
                if let Some(class) = case.shown.first() {
                    case.file = sources
                        .entry(class.clone())
                        .or_insert_with(|| command::csharp_source(class, &plan.places.root))
                        .clone();
                }
            }
            cases
        }
    };
    // Jest and Vitest list as skipped the tests of the file that were not asked for.
    let asked = |case: &Case| {
        request.picks.is_empty()
            || (request.picks.iter()).any(|p| report::belongs(&case.path, &p.path, p.many))
    };
    cases.retain(|c| c.status != Status::Skipped || asked(c));
    Ok(cases)
}

fn java_reports(folder: &Path, plan: &Plan, since: SystemTime) -> Vec<Case> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let recent = e
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|m| m >= since);
            name.starts_with("TEST-") && name.ends_with(".xml") && recent
        })
        .map(|e| e.path())
        .collect();
    files.sort();
    let mut out = Vec::new();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let Ok(mut cases) = report::junit(&text, Flavor::Java, &plan.places, None) else {
            continue;
        };
        for case in &mut cases {
            if let Some(class) = case.shown.first() {
                case.file = command::java_source(class, &file);
            }
        }
        out.extend(cases);
    }
    out
}

#[cfg(test)]
#[path = "../../../test/features/testing/run_tests.rs"]
mod tests;
