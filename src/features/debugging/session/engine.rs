//! The thread of a session that speaks to the adapter. It follows the protocol on every
//! connection (the first one, and those of the child sessions an adapter asks for), keeps what
//! the threads of the program do, and tells the session what to show.

use super::{
    Prepare, dap, key,
    link::{self, Closer, Link, Started},
    process::{self, Process},
};
use crate::features::debugging::{
    adapters::{self, Adapter, Connection, companion::Parts},
    model::{
        Breakpoint, Filter, Frame, Output, Scope, State, Stop, Stream, Thread, Variable, Watched,
    },
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufReader, Write},
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
    },
    thread,
    time::{Duration, Instant},
};

/// How long the program is given to end when asked to, before the adapter is told to leave.
const TERMINATE: Duration = Duration::from_secs(3);
/// How long the adapter is given to leave, before it is closed.
const DISCONNECT: Duration = Duration::from_secs(2);
/// The same, when nobody looks at the session any more.
const DROPPED: Duration = Duration::from_secs(1);
/// How long the process of the adapter is given to end by itself once the session is over.
const LINGER: Duration = Duration::from_millis(300);
/// The most frames asked of a stack.
const FRAMES: u64 = 200;
/// The first connection: the one the session was started with.
const ROOT: usize = 0;

/// What the session asks of its thread.
pub enum Command {
    Breakpoints(PathBuf, Vec<Breakpoint>),
    /// The kinds of exception to stop on (their filters) changed.
    Exceptions(Vec<String>),
    /// Evaluates a watch in the selected frame.
    Watch(String),
    /// Gives a variable (its name, in the container `reference`) a new value.
    SetVariable {
        reference: i64,
        name: String,
        value: String,
    },
    Resume,
    Pause,
    StepOver,
    StepInto,
    StepOut,
    SelectThread(i64),
    SelectFrame(usize),
    Variables(i64),
    Evaluate(String),
    Stop,
    /// The session is dropped: everything is to be ended, quickly.
    Drop,
}

/// What the thread tells the session to show.
pub enum Event {
    State(State),
    Threads(Vec<Thread>),
    /// Another thread is shown, or the one shown stopped or runs again: its frames, scopes and
    /// variables are forgotten.
    Stack {
        thread: Option<i64>,
        stop: Option<Stop>,
    },
    Frames(Vec<Frame>),
    Scopes {
        frame: usize,
        scopes: Vec<Scope>,
    },
    Variables(i64, Vec<Variable>),
    /// The value of a watch in the selected frame.
    Watched(String, Watched),
    /// A value was changed: the variables and the watches are to be read again.
    Changed,
    /// What the adapter can do, its `adapterID`, and the kinds of exception it stops on.
    Adapter {
        id: String,
        capabilities: Value,
        filters: Vec<Filter>,
    },
    Output(Output),
    /// Whether each breakpoint of a file (its key, see [`key`]) could be placed, by line.
    Verified(String, HashMap<usize, bool>),
    Exited(i64),
    Ended(Option<String>),
}

pub enum Msg {
    Command(Command),
    /// What the preparation of the adapter is doing.
    Progress(String),
    Started(Result<Box<Started>, String>),
    /// A message of the adapter, on a connection.
    Incoming(usize, Value),
    Closed(usize),
    /// What a program started for the adapter wrote.
    Output(Stream, String),
    /// A line the adapter wrote beside the protocol.
    Log(String),
    /// The program that runs beside the debugged one ended (see `adapters::companion`).
    CompanionEnded,
}

/// Starts the threads of a session: one prepares and reaches the adapter, the other speaks to
/// it. Gives where to send the commands, and where the events come.
pub fn start(
    prepare: Prepare,
    breakpoints: HashMap<PathBuf, Vec<Breakpoint>>,
    exceptions: HashMap<String, Vec<String>>,
    repaint: Arc<dyn Fn() + Send + Sync>,
) -> (Sender<Msg>, Receiver<Event>) {
    let (inbox, messages) = mpsc::channel();
    let (events, told) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let (inbox, cancel) = (inbox.clone(), cancel.clone());
        thread::spawn(move || reach(prepare, &inbox, &cancel));
    }
    let mut engine = Engine::new(inbox.clone(), messages, events, repaint, breakpoints);
    engine.exceptions = exceptions;
    thread::spawn(move || {
        engine.run();
        cancel.store(true, Ordering::Relaxed);
    });
    (inbox, told)
}

fn reach(prepare: Prepare, inbox: &Sender<Msg>, cancel: &AtomicBool) {
    let progress = |text: String| {
        let _ = inbox.send(Msg::Progress(text));
    };
    let started = prepare(&progress).and_then(|adapter| {
        if cancel.load(Ordering::Relaxed) {
            return Err(String::new());
        }
        progress(tr!("debugging.session.connecting").to_string());
        let log = {
            let inbox = inbox.clone();
            move |line| {
                let _ = inbox.send(Msg::Log(line));
            }
        };
        let output = {
            let inbox = inbox.clone();
            move |stream, text| {
                let _ = inbox.send(Msg::Output(stream, text));
            }
        };
        link::start(adapter, log, output, cancel)
    });
    // When nobody takes it any more, the message is dropped, and the process of the adapter
    // ends with it.
    let _ = inbox.send(Msg::Started(started.map(Box::new)));
}

/// A request that waits for its answer, with what the answer is for.
enum Pending {
    Initialize,
    Launch,
    Breakpoints {
        key: String,
        /// The source the adapter was given them as (see `adapters::breakpoint_sources`).
        source: String,
        lines: Vec<usize>,
        /// Part of the configuration `configurationDone` ends.
        config: bool,
    },
    Exceptions,
    Threads,
    /// With the view it was asked for: an answer for another one is late.
    Stack(u64),
    Scopes {
        view: u64,
        frame: usize,
    },
    Variables {
        view: u64,
        reference: i64,
    },
    Evaluate,
    Watch {
        view: u64,
        frame: usize,
        expression: String,
    },
    SetVariable,
    Resume {
        /// The threads it was said to make run, with why they were stopped.
        restore: Vec<(i64, Stop)>,
        /// A `continue`, whose answer tells whether every thread runs.
        all: bool,
        /// The stops of the connection when it was asked.
        stops: u64,
    },
    /// Nothing to do but to tell why it failed.
    Told,
    Terminate,
    Disconnect,
    Quiet,
}

impl Pending {
    fn configures(&self) -> bool {
        matches!(
            self,
            Self::Exceptions | Self::Breakpoints { config: true, .. }
        )
    }
}

/// A breakpoint as an adapter placed it.
struct Placed {
    /// The source it was given as: a file may be given as several.
    source: String,
    line: usize,
    id: Option<i64>,
    verified: bool,
}

/// A connection to the adapter: a session of the protocol.
struct Conn {
    writer: Box<dyn Write + Send>,
    closer: Closer,
    seq: i64,
    pending: HashMap<i64, Pending>,
    capabilities: Value,
    /// `launch` or `attach`, and its arguments until they are sent.
    request: &'static str,
    arguments: Value,
    /// The `initialized` event came: breakpoints are sent as they change.
    configured: bool,
    /// `configurationDone` waits for the answers of the configuration.
    configuring: bool,
    /// The last stop was one of every thread.
    all_stopped: bool,
    last_stop: Option<Stop>,
    stops: u64,
    /// A `threads` request is on its way; and another is needed after it.
    asking: bool,
    again: bool,
    placed: HashMap<String, Vec<Placed>>,
    /// Asked to disconnect.
    closing: bool,
}

/// A thread of the program.
struct Tracked {
    /// As the session shows it: unique among the connections.
    id: i64,
    conn: usize,
    /// As its connection names it.
    wire: i64,
    name: String,
    /// Why it is stopped, and the number of that stop.
    stop: Option<(Stop, u64)>,
}

struct File {
    path: PathBuf,
    breakpoints: Vec<Breakpoint>,
}

#[derive(Clone, Copy)]
enum Phase {
    Terminate,
    Disconnect,
}

struct Engine {
    inbox: Sender<Msg>,
    messages: Receiver<Msg>,
    events: Sender<Event>,
    repaint: Arc<dyn Fn() + Send + Sync>,
    adapter: Option<Adapter>,
    process: Option<Process>,
    /// The programs started for the adapter (`runInTerminal`).
    programs: Vec<Process>,
    conns: HashMap<usize, Conn>,
    next_conn: usize,
    /// The breakpoints, by the key of their file.
    files: HashMap<String, File>,
    /// The kinds of exception chosen, by `adapterID`; the adapter's own choice for the others.
    exceptions: HashMap<String, Vec<String>>,
    /// The exit code of the program was told.
    exit_told: bool,
    threads: Vec<Tracked>,
    told_threads: Vec<Thread>,
    synthetic: i64,
    serial: u64,
    selected: Option<i64>,
    /// The thread and the stop the session shows.
    shown: (Option<i64>, Option<u64>),
    view: u64,
    /// The frames of the stack shown, as their connection names them.
    frames: Vec<i64>,
    frame: usize,
    state: State,
    /// The program was started: its threads say whether it runs.
    live: bool,
    /// The end of the adapter is no accident.
    expected: bool,
    leaving: Option<(Phase, Instant)>,
    dropped: bool,
    log: Vec<String>,
    /// The files found for the sources of the frames.
    paths: HashMap<String, Option<PathBuf>>,
    /// The sources each file was given to the adapter as, to take back what one no longer has.
    sources: HashMap<String, Vec<PathBuf>>,
    done: bool,
}

impl Engine {
    fn new(
        inbox: Sender<Msg>,
        messages: Receiver<Msg>,
        events: Sender<Event>,
        repaint: Arc<dyn Fn() + Send + Sync>,
        breakpoints: HashMap<PathBuf, Vec<Breakpoint>>,
    ) -> Self {
        let files = breakpoints
            .into_iter()
            .filter(|(_, breakpoints)| !breakpoints.is_empty())
            .map(|(path, breakpoints)| {
                let path = crate::project::simplify(&path);
                (key(&path), File { path, breakpoints })
            })
            .collect();
        Self {
            inbox,
            messages,
            events,
            repaint,
            adapter: None,
            process: None,
            programs: Vec::new(),
            conns: HashMap::new(),
            next_conn: ROOT,
            files,
            exceptions: HashMap::new(),
            exit_told: false,
            threads: Vec::new(),
            told_threads: Vec::new(),
            synthetic: 1 << 32,
            serial: 0,
            selected: None,
            shown: (None, None),
            view: 0,
            frames: Vec::new(),
            frame: 0,
            state: State::Starting(String::new()),
            live: false,
            expected: false,
            leaving: None,
            dropped: false,
            log: Vec::new(),
            paths: HashMap::new(),
            sources: HashMap::new(),
            done: false,
        }
    }

    fn run(mut self) {
        while !self.done {
            let wait = match self.leaving {
                Some((_, at)) => at.saturating_duration_since(Instant::now()),
                None => Duration::from_secs(3600),
            };
            if wait.is_zero() {
                self.overdue();
                continue;
            }
            match self.messages.recv_timeout(wait) {
                Ok(msg) => self.take(msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    }

    fn take(&mut self, msg: Msg) {
        match msg {
            Msg::Command(command) => self.command(command),
            Msg::Progress(text) => {
                if self.adapter.is_none() {
                    self.set_state(State::Starting(text));
                }
            }
            Msg::Started(Ok(started)) => {
                let Started {
                    adapter,
                    process,
                    link,
                } = *started;
                let request = if adapter.attach { "attach" } else { "launch" };
                let arguments = adapter.arguments.clone();
                if let Some(parts) = adapter.companion.as_ref().and_then(|c| c.take()) {
                    self.accompany(parts);
                }
                self.adapter = Some(adapter);
                self.process = process;
                self.set_state(State::Starting(
                    tr!("debugging.session.launching").to_string(),
                ));
                self.open(link, request, arguments);
            }
            Msg::Started(Err(error)) => {
                let error = self.with_log(error);
                self.finish(Some(error));
            }
            Msg::Incoming(id, message) => self.incoming(id, &message),
            Msg::Closed(id) => self.closed(id),
            Msg::Output(stream, text) => self.tell(Event::Output(Output { stream, text })),
            Msg::Log(line) => self.logged(line),
            Msg::CompanionEnded => self.stop(),
        }
    }

    /// Keeps the program that runs beside the debugged one, to end it with the session, and
    /// shows what it writes; the session ends with it.
    fn accompany(&mut self, parts: Parts) {
        let Parts {
            process,
            earlier,
            lines,
        } = parts;
        self.programs.push(process);
        let inbox = self.inbox.clone();
        thread::spawn(move || {
            for line in earlier.into_iter().chain(lines.iter()) {
                let text = format!("{line}\n");
                if inbox.send(Msg::Output(Stream::Stdout, text)).is_err() {
                    return;
                }
            }
            let _ = inbox.send(Msg::CompanionEnded);
        });
    }

    fn tell(&self, event: Event) {
        let _ = self.events.send(event);
        (self.repaint)();
    }

    /// Writes a line of the debugger in the output.
    fn say(&self, text: String) {
        self.tell(Event::Output(Output {
            stream: Stream::Console,
            text: format!("{text}\n"),
        }));
    }

    fn set_state(&mut self, state: State) {
        if self.state != state && !self.done {
            self.state = state.clone();
            self.tell(Event::State(state));
        }
    }

    fn logged(&mut self, line: String) {
        if !line.trim().is_empty() {
            self.log.push(line);
            let excess = self.log.len().saturating_sub(20);
            self.log.drain(..excess);
        }
    }

    /// The message with the last lines the adapter wrote, which tell more.
    fn with_log(&self, message: String) -> String {
        let from = self.log.len().saturating_sub(5);
        let mut text = message;
        for line in &self.log[from..] {
            text.push('\n');
            text.push_str(line);
        }
        text
    }

    // ----- Connections

    fn open(&mut self, link: Link, request: &'static str, arguments: Value) {
        let id = self.next_conn;
        self.next_conn += 1;
        let closer = link.closer();
        let Link { writer, reader, .. } = link;
        let inbox = self.inbox.clone();
        thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            while let Ok(Some(message)) = dap::read_message(&mut reader) {
                if inbox.send(Msg::Incoming(id, message)).is_err() {
                    return;
                }
            }
            let _ = inbox.send(Msg::Closed(id));
        });
        self.conns.insert(
            id,
            Conn {
                writer,
                closer,
                seq: 0,
                pending: HashMap::new(),
                capabilities: Value::Null,
                request,
                arguments,
                configured: false,
                configuring: false,
                all_stopped: false,
                last_stop: None,
                stops: 0,
                asking: false,
                again: false,
                placed: HashMap::new(),
                closing: false,
            },
        );
        let adapter = self.adapter.as_ref().map_or("", |a| a.id);
        self.request(
            id,
            "initialize",
            dap::initialize(adapter),
            Pending::Initialize,
        );
    }

    fn request(&mut self, id: usize, command: &str, arguments: Value, pending: Pending) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.seq += 1;
        let message = json!({
            "seq": conn.seq,
            "type": "request",
            "command": command,
            "arguments": arguments,
        });
        // A connection that cannot be written to is closed: its reader tells so.
        if dap::write_message(&mut conn.writer, &message).is_ok() {
            conn.pending.insert(conn.seq, pending);
        }
    }

    fn supports(&self, id: usize, capability: &str) -> bool {
        (self.conns.get(&id)).is_some_and(|c| c.capabilities[capability] == true)
    }

    fn closed(&mut self, id: usize) {
        if !self.conns.contains_key(&id) {
            return;
        }
        if id != ROOT {
            return self.forget(id);
        }
        if self.expected {
            return self.finish(None);
        }
        // What the adapter wrote as it died is still on its way.
        if self.process.is_some() {
            let until = Instant::now() + Duration::from_millis(150);
            while let Ok(msg) =
                (self.messages).recv_timeout(until.saturating_duration_since(Instant::now()))
            {
                if let Msg::Log(line) = msg {
                    self.logged(line);
                }
            }
        }
        let error = self.with_log(tr!("debugging.session.adapter_stopped").to_string());
        self.finish(Some(error));
    }

    /// A child session is over.
    fn forget(&mut self, id: usize) {
        let Some(conn) = self.conns.remove(&id) else {
            return;
        };
        conn.closer.close();
        for key in conn.placed.keys() {
            self.tell_verified(key);
        }
        self.threads.retain(|t| t.conn != id);
        self.sync();
    }

    /// The adapter refused to start a session.
    fn refused(&mut self, id: usize, error: String) {
        if id == ROOT {
            self.finish(Some(error));
        } else {
            self.say(error);
            self.forget(id);
        }
    }

    // ----- Messages of the adapter

    fn incoming(&mut self, id: usize, message: &Value) {
        if !self.conns.contains_key(&id) {
            return;
        }
        match message["type"].as_str() {
            Some("response") => {
                let seq = message["request_seq"].as_i64().unwrap_or(0);
                let pending = (self.conns.get_mut(&id)).and_then(|c| c.pending.remove(&seq));
                if let Some(pending) = pending {
                    self.answered(id, pending, message);
                }
            }
            Some("event") => {
                let event = dap::text(message, "event");
                self.event(id, &event, &message["body"]);
            }
            Some("request") => self.asked(id, message),
            _ => {}
        }
    }

    fn answered(&mut self, id: usize, pending: Pending, message: &Value) {
        let ok = message["success"] == true;
        let body = &message["body"];
        let error = || {
            dap::error_message(message)
                .unwrap_or_else(|| tr!("debugging.session.request_failed").to_string())
        };
        match pending {
            Pending::Initialize => {
                if !ok {
                    return self.refused(id, error());
                }
                let Some(conn) = self.conns.get_mut(&id) else {
                    return;
                };
                conn.capabilities = body.clone();
                let (request, arguments) = (conn.request, conn.arguments.take());
                self.tell_adapter();
                self.request(id, request, arguments, Pending::Launch);
            }
            Pending::Launch => {
                if !ok {
                    self.refused(id, error());
                } else if id == ROOT {
                    self.live = true;
                    self.sync();
                }
            }
            Pending::Breakpoints {
                key,
                source,
                lines,
                config,
            } => {
                let told = dap::list(&body["breakpoints"]);
                let placed: Vec<Placed> = (lines.iter().enumerate())
                    .map(|(index, line)| Placed {
                        source: source.clone(),
                        line: *line,
                        id: told.get(index).and_then(|b| b["id"].as_i64()),
                        verified: ok && told.get(index).is_some_and(|b| b["verified"] == true),
                    })
                    .collect();
                if let Some(conn) = self.conns.get_mut(&id) {
                    let all = conn.placed.entry(key.clone()).or_default();
                    all.retain(|p| p.source != source);
                    all.extend(placed);
                    if all.is_empty() {
                        conn.placed.remove(&key);
                    }
                }
                self.tell_verified(&key);
                if config {
                    self.configured(id);
                }
            }
            Pending::Exceptions => self.configured(id),
            Pending::Threads => self.listed(id, ok, body),
            Pending::Stack(view) => {
                if ok && view == self.view {
                    let listed = dap::list(&body["stackFrames"]);
                    self.frames = listed
                        .iter()
                        .map(|f| f["id"].as_i64().unwrap_or(0))
                        .collect();
                    self.frame = 0;
                    let frames = (listed.iter())
                        .map(|frame| dap::frame(frame, self.place(frame)))
                        .collect();
                    self.tell(Event::Frames(frames));
                    self.ask_scopes();
                }
            }
            Pending::Scopes { view, frame } => {
                if ok && view == self.view && frame == self.frame {
                    let scopes = dap::scopes(body);
                    self.tell(Event::Scopes { frame, scopes });
                }
            }
            Pending::Variables { view, reference } => {
                if view == self.view {
                    self.tell(Event::Variables(reference, dap::variables(body)));
                }
            }
            Pending::Evaluate => {
                let result = if ok {
                    dap::text(body, "result")
                } else {
                    error()
                };
                self.say(result);
            }
            Pending::Watch {
                view,
                frame,
                expression,
            } => {
                if view == self.view && frame == self.frame {
                    let value = match ok {
                        true => Ok(dap::watched(&expression, body)),
                        false => Err(error()),
                    };
                    self.tell(Event::Watched(expression, value));
                }
            }
            Pending::SetVariable => match ok {
                true => self.tell(Event::Changed),
                false => self.say(error()),
            },
            Pending::Resume {
                restore,
                all,
                stops,
            } => {
                let same = self.conns.get(&id).is_some_and(|c| c.stops == stops);
                if !ok {
                    self.say(error());
                    if same {
                        self.stopped_again(restore);
                    }
                } else if all && same && body["allThreadsContinued"] != false {
                    self.set_running(id, None);
                    self.resumed();
                }
            }
            Pending::Told => {
                if !ok {
                    self.say(error());
                }
            }
            Pending::Terminate => {
                if !ok && let Some((Phase::Terminate, _)) = self.leaving {
                    self.leaving = Some((Phase::Terminate, Instant::now()));
                }
            }
            Pending::Disconnect => {
                if id == ROOT {
                    self.expected = true;
                    self.finish(None);
                } else if let Some(conn) = self.conns.get(&id) {
                    conn.closer.close();
                }
            }
            Pending::Quiet => {}
        }
    }

    fn event(&mut self, id: usize, event: &str, body: &Value) {
        match event {
            "initialized" => self.configure(id),
            "stopped" => self.stopped(id, body),
            "continued" => {
                let only = if body["allThreadsContinued"] == true {
                    None
                } else {
                    match body["threadId"].as_i64() {
                        Some(wire) => Some(self.thread_id(id, wire)),
                        None => return,
                    }
                };
                self.set_running(id, only);
                self.resumed();
            }
            "thread" => {
                let Some(wire) = body["threadId"].as_i64() else {
                    return;
                };
                if body["reason"] == "exited" {
                    self.threads.retain(|t| t.conn != id || t.wire != wire);
                } else {
                    self.thread_id(id, wire);
                    self.ask_threads(id);
                }
                self.sync();
            }
            "output" => {
                let text = dap::text(body, "output");
                if let Some(stream) = dap::stream(body["category"].as_str())
                    && !text.is_empty()
                {
                    self.tell(Event::Output(Output { stream, text }));
                }
            }
            "breakpoint" => {
                let breakpoint = &body["breakpoint"];
                let (Some(wanted), false) =
                    (breakpoint["id"].as_i64(), body["reason"] == "removed")
                else {
                    return;
                };
                let verified = breakpoint["verified"] == true;
                let mut changed = None;
                if let Some(conn) = self.conns.get_mut(&id) {
                    for (key, placed) in &mut conn.placed {
                        for one in placed.iter_mut().filter(|p| p.id == Some(wanted)) {
                            one.verified = verified;
                            changed = Some(key.clone());
                        }
                    }
                }
                if let Some(key) = changed {
                    self.tell_verified(&key);
                }
            }
            "capabilities" => {
                if let (Some(conn), Some(more)) =
                    (self.conns.get_mut(&id), body["capabilities"].as_object())
                {
                    if !conn.capabilities.is_object() {
                        conn.capabilities = json!({});
                    }
                    for (name, value) in more {
                        conn.capabilities[name] = value.clone();
                    }
                    self.tell_adapter();
                }
            }
            "exited" => {
                self.expected = true;
                if let Some(code) = body["exitCode"].as_i64() {
                    self.exit_told = true;
                    self.tell(Event::Exited(code));
                }
            }
            "terminated" => {
                if id == ROOT {
                    self.expected = true;
                    if !matches!(self.leaving, Some((Phase::Disconnect, _))) {
                        self.disconnect(None);
                    }
                } else {
                    // Its threads are gone; the connection goes once the adapter let it.
                    self.threads.retain(|t| t.conn != id);
                    self.sync();
                    if self.conns.get(&id).is_some_and(|c| !c.closing) {
                        if let Some(conn) = self.conns.get_mut(&id) {
                            conn.closing = true;
                        }
                        let arguments = json!({"restart": false});
                        self.request(id, "disconnect", arguments, Pending::Disconnect);
                    }
                }
            }
            _ => {}
        }
    }

    /// A request of the adapter, which waits for an answer whatever it is.
    fn asked(&mut self, id: usize, message: &Value) {
        let command = dap::text(message, "command");
        let arguments = &message["arguments"];
        let result = match command.as_str() {
            "runInTerminal" => self.run_in_terminal(arguments),
            "startDebugging" => self.start_debugging(arguments),
            _ => Err(trf!(
                "debugging.session.unsupported_request",
                command = command
            )),
        };
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.seq += 1;
        let mut response = json!({
            "seq": conn.seq,
            "type": "response",
            "request_seq": message["seq"],
            "command": command,
            "success": result.is_ok(),
        });
        match result {
            Ok(body) => response["body"] = body,
            Err(error) => response["message"] = json!(error),
        }
        let _ = dap::write_message(&mut conn.writer, &response);
    }

    /// Starts the program the adapter wants run, without a terminal: what it writes goes to the
    /// output of the session.
    fn run_in_terminal(&mut self, arguments: &Value) -> Result<Value, String> {
        let args: Vec<&str> = (dap::list(&arguments["args"]).iter())
            .filter_map(Value::as_str)
            .collect();
        let Some((program, rest)) = args.split_first() else {
            return Err(tr!("debugging.session.request_failed").to_string());
        };
        let env = arguments["env"].as_object();
        let search = env.and_then(|env| {
            (env.iter())
                .find(|(name, _)| name.eq_ignore_ascii_case("PATH"))
                .and_then(|(_, value)| value.as_str())
        });
        let mut command = process::command(Path::new(program), search);
        command
            .args(rest)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(cwd) = arguments["cwd"].as_str().filter(|c| !c.is_empty()) {
            command.current_dir(crate::project::simplify(Path::new(cwd)));
        }
        for (name, value) in env.into_iter().flatten() {
            match value.as_str() {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        let mut child = command.spawn().map_err(|error| {
            trf!(
                "debugging.session.cannot_start",
                program = program,
                error = error
            )
        })?;
        let output = |stream| {
            let inbox = self.inbox.clone();
            move |text| {
                let _ = inbox.send(Msg::Output(stream, text));
            }
        };
        if let Some(stdout) = child.stdout.take() {
            process::pump(stdout, output(Stream::Stdout));
        }
        if let Some(stderr) = child.stderr.take() {
            process::pump(stderr, output(Stream::Stderr));
        }
        let process = Process::new(child);
        let body = json!({"processId": process.id()});
        self.programs.push(process);
        Ok(body)
    }

    /// Opens the child session the adapter asks for: another connection to the same adapter,
    /// started with the configuration it gave.
    fn start_debugging(&mut self, arguments: &Value) -> Result<Value, String> {
        let Some(Connection::Tcp { host, port }) = self.adapter.as_ref().map(|a| &a.connection)
        else {
            return Err(tr!("debugging.session.no_child_session").to_string());
        };
        let never = AtomicBool::new(false);
        let link = link::connect(host, *port, Duration::from_secs(3), None, &never)?;
        let request = if arguments["request"] == "attach" {
            "attach"
        } else {
            "launch"
        };
        self.open(link, request, arguments["configuration"].clone());
        Ok(Value::Null)
    }

    // ----- Configuration

    /// The adapter takes the breakpoints: they are sent, then it is told that is all.
    fn configure(&mut self, id: usize) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        if conn.configured {
            return;
        }
        conn.configured = true;
        conn.configuring = true;
        let offered = dap::filters(&conn.capabilities);
        let adapter = self.adapter.as_ref().map_or("", |a| a.id);
        let filters = (!offered.is_empty()).then(|| match self.exceptions.get(adapter) {
            Some(chosen) => (chosen.iter())
                .filter(|c| offered.iter().any(|f| f.id == **c))
                .cloned()
                .collect(),
            None => (offered.iter())
                .filter(|f| f.default)
                .map(|f| f.id.clone())
                .collect::<Vec<String>>(),
        });
        let keys: Vec<String> = self.files.keys().cloned().collect();
        for key in keys {
            self.send_breakpoints(id, &key, true);
        }
        if let Some(filters) = filters {
            let arguments = json!({"filters": filters});
            self.request(
                id,
                "setExceptionBreakpoints",
                arguments,
                Pending::Exceptions,
            );
        }
        self.configured(id);
    }

    fn send_breakpoints(&mut self, id: usize, key: &str, config: bool) {
        let Some(file) = self.files.get(key) else {
            return;
        };
        let all: Vec<usize> = file.breakpoints.iter().map(|b| b.line).collect();
        let name = (file.path.file_name()).map(|n| n.to_string_lossy().into_owned());
        let capabilities = (self.conns.get(&id)).map_or(Value::Null, |c| c.capabilities.clone());
        let supports = |capability: &str| capabilities[capability] == true;
        let adapter = self.adapter.as_ref().map_or("", |a| a.id);
        let mut parts = adapters::breakpoint_sources(adapter, &file.path, &all);
        // A source given before and not now is told it has no breakpoint left.
        let used = self.sources.entry(key.to_string()).or_default();
        for old in used.iter() {
            if !parts.iter().any(|(source, _)| source == old) {
                parts.push((old.clone(), Vec::new()));
            }
        }
        for (source, _) in &parts {
            if !used.contains(source) {
                used.push(source.clone());
            }
        }
        let mut requests = Vec::new();
        for (source, indices) in parts {
            let lines: Vec<usize> = indices.iter().map(|&i| all[i]).collect();
            let wire: Vec<usize> = lines.iter().map(|line| line + 1).collect();
            let breakpoints: Vec<Value> = (indices.iter())
                .map(|&i| dap::source_breakpoint(&file.breakpoints[i], &supports))
                .collect();
            let source = source.to_string_lossy().into_owned();
            let arguments = json!({
                "source": {"name": name, "path": source},
                "breakpoints": breakpoints,
                "lines": wire,
                "sourceModified": false,
            });
            let pending = Pending::Breakpoints {
                key: key.to_string(),
                source,
                lines,
                config,
            };
            requests.push((arguments, pending));
        }
        for (arguments, pending) in requests {
            self.request(id, "setBreakpoints", arguments, pending);
        }
    }

    /// An answer of the configuration came: once all did, the adapter is told it is done.
    fn configured(&mut self, id: usize) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        if !conn.configuring || conn.pending.values().any(Pending::configures) {
            return;
        }
        conn.configuring = false;
        if self.supports(id, "supportsConfigurationDoneRequest") {
            self.request(id, "configurationDone", json!({}), Pending::Quiet);
        }
        self.ask_threads(id);
        if id == ROOT {
            self.live = true;
            self.sync();
        }
    }

    /// Tells the session what the adapter can do: what any of its sessions can, and the kinds
    /// of exception of the last one that offers some (the child of js-debug).
    fn tell_adapter(&self) {
        let Some(adapter) = &self.adapter else {
            return;
        };
        let mut ids: Vec<&usize> = self.conns.keys().collect();
        ids.sort();
        let mut capabilities = json!({});
        let mut filters = Vec::new();
        for id in ids {
            let conn = &self.conns[id];
            for (name, value) in conn.capabilities.as_object().into_iter().flatten() {
                if *value == true || capabilities.get(name).is_none() {
                    capabilities[name] = value.clone();
                }
            }
            let offered = dap::filters(&conn.capabilities);
            if !offered.is_empty() {
                filters = offered;
            }
        }
        self.tell(Event::Adapter {
            id: adapter.id.to_string(),
            capabilities,
            filters,
        });
    }

    fn tell_verified(&self, key: &str) {
        let mut lines = HashMap::new();
        for conn in self.conns.values() {
            for placed in conn.placed.get(key).into_iter().flatten() {
                *lines.entry(placed.line).or_insert(false) |= placed.verified;
            }
        }
        self.tell(Event::Verified(key.to_string(), lines));
    }

    // ----- Threads

    /// The thread of a connection as the session names it; it is made when it is not known.
    fn thread_id(&mut self, conn: usize, wire: i64) -> i64 {
        if let Some(thread) = (self.threads.iter()).find(|t| t.conn == conn && t.wire == wire) {
            return thread.id;
        }
        // Two connections may give the same number to their threads.
        let id = if self.threads.iter().any(|t| t.id == wire) {
            self.synthetic += 1;
            self.synthetic
        } else {
            wire
        };
        self.threads.push(Tracked {
            id,
            conn,
            wire,
            name: trf!("debugging.session.thread", id = wire),
            stop: None,
        });
        id
    }

    fn current(&self) -> Option<&Tracked> {
        let id = self.selected?;
        self.threads.iter().find(|t| t.id == id)
    }

    /// Whether the thread shown is stopped.
    fn shows_a_stop(&self) -> bool {
        self.current().is_some_and(|t| t.stop.is_some())
    }

    fn ask_threads(&mut self, id: usize) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        if conn.asking {
            conn.again = true;
        } else {
            conn.asking = true;
            self.request(id, "threads", json!({}), Pending::Threads);
        }
    }

    /// The answer to `threads`: the threads of a connection, all of them.
    fn listed(&mut self, id: usize, ok: bool, body: &Value) {
        let Some(conn) = self.conns.get_mut(&id) else {
            return;
        };
        conn.asking = false;
        let again = std::mem::take(&mut conn.again);
        let stop = conn.last_stop.clone().filter(|_| conn.all_stopped);
        if ok {
            let listed: Vec<(i64, String)> = (dap::list(&body["threads"]).iter())
                .filter_map(|t| Some((t["id"].as_i64()?, dap::text(t, "name"))))
                .collect();
            (self.threads)
                .retain(|t| t.conn != id || listed.iter().any(|(wire, _)| *wire == t.wire));
            for (wire, name) in listed {
                let thread = self.thread_id(id, wire);
                self.serial += 1;
                let serial = self.serial;
                if let Some(tracked) = self.threads.iter_mut().find(|t| t.id == thread) {
                    if !name.is_empty() {
                        tracked.name = name;
                    }
                    if tracked.stop.is_none()
                        && let Some(stop) = &stop
                    {
                        tracked.stop = Some((stop.clone(), serial));
                    }
                }
            }
        }
        if again {
            self.ask_threads(id);
        }
        self.sync();
    }

    fn stopped(&mut self, id: usize, body: &Value) {
        let all = body["allThreadsStopped"] == true;
        let thread = body["threadId"]
            .as_i64()
            .map(|wire| self.thread_id(id, wire));
        let stop = Stop {
            reason: dap::text(body, "reason"),
            description: (body["text"].as_str())
                .or(body["description"].as_str())
                .filter(|t| !t.is_empty())
                .map(String::from),
            thread,
        };
        if let Some(conn) = self.conns.get_mut(&id) {
            conn.stops += 1;
            conn.all_stopped = all;
            conn.last_stop = Some(stop.clone());
        }
        for tracked in self.threads.iter_mut().filter(|t| t.conn == id) {
            if Some(tracked.id) == thread || (all && tracked.stop.is_none()) {
                self.serial += 1;
                tracked.stop = Some((stop.clone(), self.serial));
            }
        }
        let keep = body["preserveFocusHint"] == true && self.shows_a_stop();
        if !keep {
            let focus = thread.or_else(|| {
                (self.threads.iter())
                    .find(|t| t.conn == id && t.stop.is_some())
                    .map(|t| t.id)
            });
            if focus.is_some() {
                self.selected = focus;
            }
        }
        self.live = true;
        self.ask_threads(id);
        self.sync();
    }

    /// Marks as running the threads of a connection, or one of them. Gives those that were
    /// stopped, with why.
    fn set_running(&mut self, conn: usize, only: Option<i64>) -> Vec<(i64, Stop)> {
        let mut resumed = Vec::new();
        for thread in &mut self.threads {
            if thread.conn == conn
                && only.is_none_or(|id| id == thread.id)
                && let Some((stop, _)) = thread.stop.take()
            {
                resumed.push((thread.id, stop));
            }
        }
        if only.is_none()
            && let Some(conn) = self.conns.get_mut(&conn)
        {
            conn.all_stopped = false;
        }
        resumed
    }

    /// Threads run again: another one that is still stopped is shown.
    fn resumed(&mut self) {
        if !self.shows_a_stop()
            && let Some(other) = self.threads.iter().find(|t| t.stop.is_some())
        {
            self.selected = Some(other.id);
        }
        self.sync();
    }

    /// The adapter refused to make these threads run: they are stopped as they were.
    fn stopped_again(&mut self, threads: Vec<(i64, Stop)>) {
        let first = threads.first().map(|(id, _)| *id);
        for (id, stop) in threads {
            self.serial += 1;
            let serial = self.serial;
            if let Some(thread) = self.threads.iter_mut().find(|t| t.id == id) {
                thread.stop = Some((stop, serial));
            }
        }
        if !self.shows_a_stop() && first.is_some() {
            self.selected = first;
        }
        self.sync();
    }

    /// Tells the session what changed of the threads, of the one it shows and of the state.
    fn sync(&mut self) {
        let threads: Vec<Thread> = (self.threads.iter())
            .map(|t| Thread {
                id: t.id,
                name: t.name.clone(),
            })
            .collect();
        if threads != self.told_threads {
            self.told_threads = threads.clone();
            self.tell(Event::Threads(threads));
        }
        if self.current().is_none() {
            self.selected = (self.threads.iter())
                .find(|t| t.stop.is_some())
                .or(self.threads.first())
                .map(|t| t.id);
        }
        let current = self.current().map(|t| (t.conn, t.wire, t.stop.clone()));
        let stop = current.as_ref().and_then(|(_, _, stop)| stop.clone());
        let shown = (self.selected, stop.as_ref().map(|(_, serial)| *serial));
        if shown != self.shown {
            self.shown = shown;
            self.view += 1;
            self.frames.clear();
            self.frame = 0;
            self.tell(Event::Stack {
                thread: self.selected,
                stop: stop.as_ref().map(|(stop, _)| stop.clone()),
            });
            if let (Some((conn, wire, _)), true) = (current, stop.is_some()) {
                let arguments = json!({"threadId": wire, "startFrame": 0, "levels": FRAMES});
                self.request(conn, "stackTrace", arguments, Pending::Stack(self.view));
            }
        }
        if self.live {
            self.set_state(if stop.is_some() {
                State::Stopped
            } else {
                State::Running
            });
        }
    }

    fn ask_scopes(&mut self) {
        let (Some(conn), Some(frame)) = (
            self.current().map(|t| t.conn),
            self.frames.get(self.frame).copied(),
        ) else {
            return;
        };
        let pending = Pending::Scopes {
            view: self.view,
            frame: self.frame,
        };
        self.request(conn, "scopes", json!({"frameId": frame}), pending);
    }

    /// The file of the source of a frame: the one of the project it names, when it is on the
    /// disk. Adapters do not all write a path the way the IDE does.
    fn place(&mut self, frame: &Value) -> Option<PathBuf> {
        let path = Path::new(dap::source_path(frame)?);
        let key = key(path);
        if let Some(file) = self.files.get(&key) {
            return Some(file.path.clone());
        }
        (self.paths.entry(key))
            .or_insert_with(|| {
                path.is_file().then(|| {
                    let real = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
                    crate::project::simplify(&real)
                })
            })
            .clone()
    }

    // ----- Commands of the session

    fn command(&mut self, command: Command) {
        match command {
            Command::Breakpoints(path, breakpoints) => {
                let path = crate::project::simplify(&path);
                let key = key(&path);
                self.files.insert(key.clone(), File { path, breakpoints });
                let configured: Vec<usize> = (self.conns.iter())
                    .filter(|(_, conn)| conn.configured && !conn.closing)
                    .map(|(id, _)| *id)
                    .collect();
                for id in configured {
                    self.send_breakpoints(id, &key, false);
                }
                if self
                    .files
                    .get(&key)
                    .is_some_and(|f| f.breakpoints.is_empty())
                {
                    self.files.remove(&key);
                }
            }
            Command::Resume => self.go("continue"),
            Command::StepOver => self.go("next"),
            Command::StepInto => self.go("stepIn"),
            Command::StepOut => self.go("stepOut"),
            Command::Pause => {
                if let Some((conn, wire)) = (self.current())
                    .filter(|t| t.stop.is_none())
                    .map(|t| (t.conn, t.wire))
                {
                    self.request(conn, "pause", json!({"threadId": wire}), Pending::Told);
                }
            }
            Command::SelectThread(id) => {
                if self.threads.iter().any(|t| t.id == id) {
                    self.selected = Some(id);
                    self.sync();
                }
            }
            Command::SelectFrame(index) => {
                if index < self.frames.len() {
                    self.frame = index;
                    self.ask_scopes();
                }
            }
            Command::Variables(reference) => {
                let pending = Pending::Variables {
                    view: self.view,
                    reference,
                };
                match self.current().filter(|t| t.stop.is_some()).map(|t| t.conn) {
                    Some(conn) => {
                        let arguments = json!({"variablesReference": reference});
                        self.request(conn, "variables", arguments, pending);
                    }
                    None => self.tell(Event::Variables(reference, Vec::new())),
                }
            }
            Command::Evaluate(expression) => {
                let mut arguments = json!({"expression": expression, "context": "repl"});
                let stopped = self.shows_a_stop();
                if let (true, Some(frame)) = (stopped, self.frames.get(self.frame)) {
                    arguments["frameId"] = json!(frame);
                }
                // Without a thread, the last session opened is the one of the program.
                let conn =
                    (self.current().map(|t| t.conn)).or_else(|| self.conns.keys().copied().max());
                if let Some(conn) = conn {
                    self.request(conn, "evaluate", arguments, Pending::Evaluate);
                }
            }
            Command::Exceptions(filters) => {
                if let Some(adapter) = self.adapter.as_ref().map(|a| a.id.to_string()) {
                    self.exceptions.insert(adapter, filters.clone());
                }
                let offering: Vec<usize> = (self.conns.iter())
                    .filter(|(_, c)| c.configured && !c.closing)
                    .filter(|(_, c)| !dap::filters(&c.capabilities).is_empty())
                    .map(|(id, _)| *id)
                    .collect();
                for id in offering {
                    let arguments = json!({"filters": filters});
                    self.request(id, "setExceptionBreakpoints", arguments, Pending::Told);
                }
            }
            Command::Watch(expression) => {
                let current = (self.current())
                    .filter(|t| t.stop.is_some())
                    .map(|t| t.conn);
                let (Some(conn), Some(frame)) = (current, self.frames.get(self.frame).copied())
                else {
                    let error = tr!("debugging.session.not_stopped").to_string();
                    return self.tell(Event::Watched(expression, Err(error)));
                };
                let arguments =
                    json!({"expression": expression, "context": "watch", "frameId": frame});
                let pending = Pending::Watch {
                    view: self.view,
                    frame: self.frame,
                    expression,
                };
                self.request(conn, "evaluate", arguments, pending);
            }
            Command::SetVariable {
                reference,
                name,
                value,
            } => {
                let current = (self.current())
                    .filter(|t| t.stop.is_some())
                    .map(|t| t.conn);
                let Some(conn) = current else {
                    return;
                };
                if !self.supports(conn, "supportsSetVariable") {
                    return self.say(tr!("debugging.session.cannot_set").to_string());
                }
                let arguments =
                    json!({"variablesReference": reference, "name": name, "value": value});
                self.request(conn, "setVariable", arguments, Pending::SetVariable);
            }
            Command::Stop => self.stop(),
            Command::Drop => {
                self.dropped = true;
                self.expected = true;
                if !self.conns.contains_key(&ROOT) {
                    self.finish(None);
                } else if matches!(self.leaving, Some((Phase::Disconnect, _))) {
                    self.leaving = Some((Phase::Disconnect, Instant::now() + DROPPED));
                } else {
                    self.disconnect(Some(!self.attached()));
                }
            }
        }
    }

    /// Makes the thread shown run, with a `continue` or a step.
    fn go(&mut self, command: &str) {
        let Some((thread, id, wire)) = (self.current())
            .filter(|t| t.stop.is_some())
            .map(|t| (t.id, t.conn, t.wire))
        else {
            return;
        };
        let Some((all_stopped, stops)) = self.conns.get(&id).map(|c| (c.all_stopped, c.stops))
        else {
            return;
        };
        let restore = self.set_running(id, (!all_stopped).then_some(thread));
        let pending = Pending::Resume {
            restore,
            all: command == "continue",
            stops,
        };
        self.request(id, command, json!({"threadId": wire}), pending);
        self.resumed();
    }

    // ----- The end

    fn attached(&self) -> bool {
        self.adapter.as_ref().is_some_and(|a| a.attach)
    }

    /// Ends the program: it is asked to end, then the adapter to leave, then both are made to.
    /// Asked again, it does not wait for them.
    fn stop(&mut self) {
        if !self.conns.contains_key(&ROOT) {
            return self.finish(None);
        }
        self.expected = true;
        match self.leaving {
            Some((phase, _)) => self.leaving = Some((phase, Instant::now())),
            None if !self.attached() && self.supports(ROOT, "supportsTerminateRequest") => {
                let arguments = json!({"restart": false});
                self.request(ROOT, "terminate", arguments, Pending::Terminate);
                self.leaving = Some((Phase::Terminate, Instant::now() + TERMINATE));
            }
            None => self.disconnect(Some(!self.attached())),
        }
    }

    /// What is asked for did not come in time.
    fn overdue(&mut self) {
        match self.leaving {
            Some((Phase::Terminate, _)) => self.disconnect(Some(true)),
            Some((Phase::Disconnect, _)) => self.finish(None),
            None => {}
        }
    }

    /// Tells every session of the adapter to leave, with what to do of the program when it is
    /// not what the adapter does by itself.
    fn disconnect(&mut self, terminate: Option<bool>) {
        let mut arguments = json!({"restart": false});
        if let Some(terminate) = terminate {
            arguments["terminateDebuggee"] = json!(terminate);
        }
        let mut open: Vec<usize> = (self.conns.iter())
            .filter(|(_, conn)| !conn.closing)
            .map(|(id, _)| *id)
            .collect();
        // The children first: the first session ends the adapter.
        open.sort_unstable_by(|a, b| b.cmp(a));
        for id in open {
            if let Some(conn) = self.conns.get_mut(&id) {
                conn.closing = true;
            }
            self.request(id, "disconnect", arguments.clone(), Pending::Disconnect);
        }
        let wait = if self.dropped { DROPPED } else { DISCONNECT };
        self.leaving = Some((Phase::Disconnect, Instant::now() + wait));
    }

    /// The session is over: nothing of it is left running.
    fn finish(&mut self, error: Option<String>) {
        if self.done {
            return;
        }
        for (_, conn) in self.conns.drain() {
            conn.closer.close();
        }
        if let Some(mut process) = self.process.take() {
            process.leave(if self.dropped { Duration::ZERO } else { LINGER });
        }
        // The adapter did not tell how the program it had the IDE start ended (js-debug never
        // does): the process says it.
        if !self.exit_told && !self.dropped {
            let code = (self.programs.iter_mut()).find_map(|program| program.exit_code(LINGER));
            if let Some(code) = code {
                self.exit_told = true;
                self.tell(Event::Exited(code));
            }
        }
        for mut program in self.programs.drain(..) {
            program.end();
        }
        self.threads.clear();
        self.done = true;
        self.tell(Event::Ended(error));
    }
}
