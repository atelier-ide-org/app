use super::*;
use crate::features::debugging::{
    adapters::Connection,
    model::{Breakpoint, Stream},
};
use serde_json::{Value, json};
use std::{
    io::{BufReader, Write},
    net::{Shutdown, TcpListener, TcpStream},
    sync::{Mutex, mpsc},
    time::{Duration, Instant},
};

/// What a fake adapter does that the usual one does not.
#[derive(Clone, Default)]
struct Script {
    /// It closes its connection when asked to continue.
    dies: bool,
    /// Its first session only asks for a child one, as js-debug does.
    parent: bool,
    /// It cannot ask the program to end.
    no_terminate: bool,
    /// The program it asks the IDE to run.
    terminal: Option<Value>,
    /// It does not tell the exit code of the program, as js-debug.
    no_exit_code: bool,
}

/// Everything a fake adapter received: the connection, the command (`response:` before the one
/// of an answer) and the arguments (the whole message of an answer).
type Seen = Arc<Mutex<Vec<(usize, String, Value)>>>;

/// An adapter on a local socket, which stops the program on a breakpoint as soon as it runs.
struct Fake {
    port: u16,
    seen: Seen,
}

impl Fake {
    fn start(script: Script) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("socket");
        let port = listener.local_addr().expect("address").port();
        let seen = Seen::default();
        let streams = Arc::new(Mutex::new(Vec::new()));
        let all = seen.clone();
        std::thread::spawn(move || {
            for (index, stream) in listener.incoming().flatten().enumerate() {
                streams
                    .lock()
                    .unwrap()
                    .push(stream.try_clone().expect("clone"));
                let (script, seen, streams) = (script.clone(), all.clone(), streams.clone());
                std::thread::spawn(move || serve(index, stream, &script, &seen, &streams));
            }
        });
        Self { port, seen }
    }

    /// The arguments of the requests of a command, with their connection.
    fn requests(&self, command: &str) -> Vec<(usize, Value)> {
        (self.seen.lock().unwrap().iter())
            .filter(|(_, name, _)| name == command)
            .map(|(conn, _, arguments)| (*conn, arguments.clone()))
            .collect()
    }

    /// The commands a connection received, in order.
    fn commands(&self, conn: usize) -> Vec<String> {
        (self.seen.lock().unwrap().iter())
            .filter(|(from, _, _)| *from == conn)
            .map(|(_, name, _)| name.clone())
            .collect()
    }
}

fn send(mut stream: &TcpStream, message: &Value) {
    let _ = dap::write_message(&mut stream, message);
}

fn event(stream: &TcpStream, name: &str, body: Value) {
    send(
        stream,
        &json!({"seq": 0, "type": "event", "event": name, "body": body}),
    );
}

fn respond(stream: &TcpStream, request: &Value, body: Value) {
    send(
        stream,
        &json!({
            "seq": 0,
            "type": "response",
            "request_seq": request["seq"],
            "command": request["command"],
            "success": true,
            "body": body,
        }),
    );
}

fn ask(stream: &TcpStream, command: &str, arguments: Value) {
    send(
        stream,
        &json!({"seq": 900, "type": "request", "command": command, "arguments": arguments}),
    );
}

fn stopped(stream: &TcpStream, reason: &str) {
    event(
        stream,
        "stopped",
        json!({
            "reason": reason,
            "description": format!("Paused on {reason}"),
            "threadId": 1,
            "allThreadsStopped": true,
        }),
    );
}

fn serve(
    index: usize,
    stream: TcpStream,
    script: &Script,
    seen: &Seen,
    streams: &Mutex<Vec<TcpStream>>,
) {
    let mut reader = BufReader::new(stream.try_clone().expect("clone"));
    let stream = &stream;
    let only_parent = script.parent && index == 0;
    let mut launch = Value::Null;
    let mut program = String::new();
    let mut line = 3;
    let mut x: Option<String> = None;
    while let Ok(Some(message)) = dap::read_message(&mut reader) {
        let command = dap::text(&message, "command");
        let arguments = &message["arguments"];
        if message["type"] == "response" {
            let name = format!("response:{command}");
            seen.lock().unwrap().push((index, name, message.clone()));
            continue;
        }
        (seen.lock().unwrap()).push((index, command.clone(), arguments.clone()));
        match command.as_str() {
            "initialize" => {
                let mut capabilities = json!({
                    "supportsConfigurationDoneRequest": true,
                    "supportsTerminateRequest": !script.no_terminate,
                    "supportsConditionalBreakpoints": true,
                    "supportsHitConditionalBreakpoints": true,
                    "supportsLogPoints": false,
                    "supportsSetVariable": true,
                    "exceptionBreakpointFilters": [
                        {"filter": "raised", "label": "Raised", "default": false},
                        {"filter": "uncaught", "label": "Uncaught", "default": true},
                    ],
                });
                if only_parent {
                    capabilities["exceptionBreakpointFilters"] = json!([]);
                }
                respond(stream, &message, capabilities);
            }
            // As debugpy does: the answer comes once the configuration is done.
            "launch" | "attach" => {
                program = dap::text(arguments, "program");
                launch = message.clone();
                event(stream, "initialized", json!({}));
            }
            "setBreakpoints" => {
                let placed: Vec<Value> = (dap::list(&arguments["breakpoints"]).iter())
                    .enumerate()
                    .map(|(at, wanted)| {
                        json!({"id": 10 + at, "verified": wanted["line"] != 14, "line": wanted["line"]})
                    })
                    .collect();
                respond(stream, &message, json!({"breakpoints": placed}));
            }
            "configurationDone" => {
                respond(stream, &message, json!({}));
                respond(stream, &launch, json!({}));
                if only_parent {
                    let configuration =
                        json!({"name": "child", "program": program, "__pendingTargetId": "7"});
                    let arguments = json!({"request": "launch", "configuration": configuration});
                    ask(stream, "startDebugging", arguments);
                    continue;
                }
                if let Some(terminal) = &script.terminal {
                    ask(stream, "runInTerminal", terminal.clone());
                }
                event(
                    stream,
                    "thread",
                    json!({"reason": "started", "threadId": 1}),
                );
                event(
                    stream,
                    "output",
                    json!({"category": "stdout", "output": "hello\n"}),
                );
                event(
                    stream,
                    "output",
                    json!({"category": "telemetry", "output": "noise"}),
                );
                event(stream, "output", json!({"output": "debugger says\n"}));
                stopped(stream, "breakpoint");
            }
            "threads" => {
                let threads = if only_parent {
                    json!([])
                } else {
                    json!([{"id": 1, "name": "main"}, {"id": 2, "name": "worker"}])
                };
                respond(stream, &message, json!({"threads": threads}));
            }
            "stackTrace" => {
                let base = arguments["threadId"].as_i64().unwrap_or(0) * 100;
                let frames = json!([
                    {"id": base, "name": "main", "line": line, "column": 5,
                        "source": {"name": "main.rs", "path": program}},
                    {"id": base + 1, "name": "start", "line": 40, "column": 1,
                        "source": {"path": "<internals>/start", "sourceReference": 9}},
                ]);
                respond(
                    stream,
                    &message,
                    json!({"stackFrames": frames, "totalFrames": 2}),
                );
            }
            "scopes" => {
                let reference = arguments["frameId"].as_i64().unwrap_or(0) * 10;
                let scopes = json!([
                    {"name": "Locals", "variablesReference": reference, "expensive": false},
                    {"name": "Globals", "variablesReference": reference + 1, "expensive": true},
                ]);
                respond(stream, &message, json!({"scopes": scopes}));
            }
            "variables" => {
                let reference = arguments["variablesReference"].as_i64().unwrap_or(0);
                let variables = json!([
                    {"name": "x", "value": x.clone().unwrap_or(line.to_string()), "type": "i32",
                        "variablesReference": 0, "evaluateName": "x"},
                    {"name": "v", "value": "Vec(2)", "variablesReference": reference + 5},
                ]);
                respond(stream, &message, json!({"variables": variables}));
            }
            "next" | "stepIn" | "stepOut" => {
                respond(stream, &message, json!({}));
                line += 1;
                event(
                    stream,
                    "continued",
                    json!({"threadId": 1, "allThreadsContinued": true}),
                );
                stopped(stream, "step");
            }
            "continue" => {
                if script.dies {
                    let _ = stream.shutdown(Shutdown::Both);
                    return;
                }
                respond(stream, &message, json!({"allThreadsContinued": true}));
                event(
                    stream,
                    "output",
                    json!({"category": "stderr", "output": "bye\n"}),
                );
                if !script.no_exit_code {
                    event(stream, "exited", json!({"exitCode": 3}));
                }
                event(stream, "terminated", json!({}));
            }
            "pause" => {
                respond(stream, &message, json!({}));
                stopped(stream, "pause");
            }
            "setVariable" if arguments["name"] == "x" => {
                x = Some(dap::text(arguments, "value"));
                respond(stream, &message, json!({"value": x}));
            }
            "evaluate" if arguments["expression"] == "bad" => send(
                stream,
                &json!({
                    "seq": 0,
                    "type": "response",
                    "request_seq": message["seq"],
                    "command": command,
                    "success": false,
                    "message": "bad is not defined",
                }),
            ),
            "evaluate" => {
                let expression = dap::text(arguments, "expression");
                match expression.as_str() {
                    "run" => event(
                        stream,
                        "continued",
                        json!({"threadId": 1, "allThreadsContinued": true}),
                    ),
                    "unverify" => event(
                        stream,
                        "breakpoint",
                        json!({"reason": "changed", "breakpoint": {"id": 10, "verified": false}}),
                    ),
                    _ => {}
                }
                respond(
                    stream,
                    &message,
                    json!({"result": format!("{expression} = 42"), "variablesReference": 0}),
                );
            }
            "terminate" => {
                respond(stream, &message, json!({}));
                event(stream, "terminated", json!({}));
            }
            "disconnect" => {
                respond(stream, &message, json!({}));
                let _ = stream.shutdown(Shutdown::Both);
                // As js-debug, the parent ends once its child is gone: on another
                // connection, so only then is the child's exit code surely read first.
                if index > 0 {
                    event(&streams.lock().unwrap()[0], "terminated", json!({}));
                }
                return;
            }
            _ => send(
                stream,
                &json!({
                    "seq": 0,
                    "type": "response",
                    "request_seq": message["seq"],
                    "command": command,
                    "success": false,
                    "message": "unknown",
                }),
            ),
        }
    }
}

/// A file of a program, and the path as it is known to the IDE.
fn source(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-debug-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("folder");
    let file = dir.join("main.rs");
    std::fs::write(&file, "fn main() {}\n").expect("file");
    crate::project::simplify(&file.canonicalize().expect("canonical"))
}

/// The path as another program may write it.
fn written_otherwise(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    if cfg!(windows) {
        text.to_uppercase().replace('\\', "/")
    } else {
        text
    }
}

fn adapter(port: u16, arguments: Value) -> Adapter {
    Adapter {
        id: "fake",
        program: None,
        args: Vec::new(),
        cwd: std::env::temp_dir(),
        env: Vec::new(),
        connection: Connection::Tcp {
            host: "127.0.0.1".to_string(),
            port,
        },
        attach: false,
        arguments,
        companion: None,
    }
}

/// Plain breakpoints on these lines.
fn at(lines: &[usize]) -> Vec<Breakpoint> {
    lines.iter().map(|&line| Breakpoint::at(line)).collect()
}

fn session_of(adapter: Adapter, breakpoints: HashMap<PathBuf, Vec<Breakpoint>>) -> Session {
    Session::start(
        "test".to_string(),
        Box::new(move |_| Ok(adapter)),
        breakpoints,
        HashMap::new(),
        Arc::new(|| {}),
    )
}

/// A session on a fake adapter, with breakpoints on the lines 1 and 13 of `file`.
fn session(fake: &Fake, file: &Path) -> Session {
    let arguments = json!({"program": written_otherwise(file), "stopOnEntry": false});
    let breakpoints = HashMap::from([(file.to_path_buf(), at(&[1, 13]))]);
    session_of(adapter(fake.port, arguments), breakpoints)
}

fn wait(session: &mut Session, what: &str, done: impl Fn(&mut Session) -> bool) {
    let start = Instant::now();
    loop {
        session.poll();
        if done(session) {
            return;
        }
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "never {what}: {:?}, error {:?}, output {:?}",
            session.state(),
            session.error(),
            session.output()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn wait_for(what: &str, done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(30), "never {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Stopped on the breakpoint, with the frames and the scopes of the stop.
fn wait_stopped(session: &mut Session) {
    wait(session, "stopped", |s| {
        *s.state() == State::Stopped && !s.scopes().is_empty()
    });
}

fn wrote(session: &Session, stream: Stream, text: &str) -> bool {
    (session.output().iter()).any(|o| o.stream == stream && o.text.contains(text))
}

#[test]
fn the_handshake_configures_the_adapter_before_the_launch_is_answered() {
    let fake = Fake::start(Script::default());
    let file = source("handshake");
    let mut session = session(&fake, &file);
    assert!(matches!(session.state(), State::Starting(_)));
    wait_stopped(&mut session);

    assert_eq!(
        fake.commands(0)[..5],
        [
            "initialize",
            "launch",
            "setBreakpoints",
            "setExceptionBreakpoints",
            "configurationDone"
        ]
    );
    let initialize = &fake.requests("initialize")[0].1;
    assert_eq!(initialize["clientID"], "atelier");
    assert_eq!(initialize["adapterID"], "fake");
    assert_eq!(initialize["linesStartAt1"], true);
    let launch = &fake.requests("launch")[0].1;
    assert_eq!(launch["stopOnEntry"], false);
    let breakpoints = &fake.requests("setBreakpoints")[0].1;
    assert_eq!(
        breakpoints["source"]["path"],
        file.to_string_lossy().as_ref()
    );
    assert_eq!(
        breakpoints["breakpoints"],
        json!([{"line": 2}, {"line": 14}])
    );
    let exceptions = &fake.requests("setExceptionBreakpoints")[0].1;
    assert_eq!(exceptions["filters"], json!(["uncaught"]));

    assert_eq!(session.verified(&file, 1), Some(true));
    assert_eq!(session.verified(&file, 13), Some(false));
    assert_eq!(session.verified(&file, 5), None);
    let other = PathBuf::from(written_otherwise(&file));
    assert_eq!(session.verified(&other, 1), Some(true));
    assert_eq!(session.title(), "test");
    assert!(session.revision() > 0);
}

#[test]
fn a_stop_shows_the_threads_the_frames_the_scopes_and_the_variables() {
    let fake = Fake::start(Script::default());
    let file = source("stop");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);
    wait(&mut session, "the names of the threads", |s| {
        s.threads().len() == 2
    });

    let names: Vec<&str> = session.threads().iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["main", "worker"]);
    assert_eq!(session.thread(), Some(1));
    let stop = session.stop_info().expect("stop");
    assert_eq!(stop.reason, "breakpoint");
    assert_eq!(stop.description.as_deref(), Some("Paused on breakpoint"));
    assert_eq!(stop.thread, Some(1));

    let frames = session.frames();
    assert_eq!(frames.len(), 2);
    assert_eq!((frames[0].id, frames[0].name.as_str()), (100, "main"));
    // The adapter wrote the path its own way: it is the file of the IDE all the same.
    assert_eq!(frames[0].path.as_deref(), Some(file.as_path()));
    assert_eq!((frames[0].line, frames[0].column), (2, 4));
    assert_eq!(frames[1].path, None);
    assert_eq!(session.location(), Some((file.as_path(), 2)));

    let scopes = session.scopes();
    assert_eq!(
        (scopes[0].name.as_str(), scopes[0].reference),
        ("Locals", 1000)
    );
    assert!(scopes[1].expensive);
    assert!(session.variables(1000).is_none());
    wait(&mut session, "the variables", |s| {
        s.variables(1000).is_some()
    });
    let variables = session.variables(1000).expect("variables").to_vec();
    assert_eq!(
        (variables[0].name.as_str(), variables[0].value.as_str()),
        ("x", "3")
    );
    assert_eq!(variables[0].kind.as_deref(), Some("i32"));
    assert_eq!(variables[1].reference, 1005);
    assert_eq!(fake.requests("variables").len(), 1);

    session.select_frame(1);
    assert_eq!(session.frame(), 1);
    assert_eq!(session.location(), None);
    wait(&mut session, "the scopes of the frame", |s| {
        s.scopes()
            .first()
            .is_some_and(|scope| scope.reference == 1010)
    });

    session.select_thread(2);
    assert_eq!(session.thread(), Some(2));
    wait(&mut session, "the frames of the thread", |s| {
        s.frames().first().is_some_and(|frame| frame.id == 200)
    });
    assert_eq!(*session.state(), State::Stopped);
    assert_eq!(session.frame(), 0);
}

#[test]
fn a_step_stops_further_and_forgets_the_variables() {
    let fake = Fake::start(Script::default());
    let file = source("step");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);
    wait(&mut session, "the variables", |s| {
        s.variables(1000).is_some()
    });

    session.step_over();
    wait(&mut session, "the next line", |s| {
        s.location().is_some_and(|(_, line)| line == 3) && !s.scopes().is_empty()
    });
    assert_eq!(*session.state(), State::Stopped);
    assert_eq!(session.stop_info().expect("stop").reason, "step");
    assert!(session.variables(1000).is_none());
    wait(&mut session, "the variables of the step", |s| {
        s.variables(1000).is_some_and(|v| v[0].value == "4")
    });

    session.step_into();
    wait(&mut session, "the line stepped into", |s| {
        s.location().is_some_and(|(_, line)| line == 4)
    });
    session.step_out();
    wait(&mut session, "the line stepped out to", |s| {
        s.location().is_some_and(|(_, line)| line == 5)
    });
    for command in ["next", "stepIn", "stepOut"] {
        assert_eq!(
            fake.requests(command),
            [(0, json!({"threadId": 1}))],
            "{command}"
        );
    }
}

#[test]
fn the_output_keeps_its_streams_and_the_end_its_exit_code() {
    let fake = Fake::start(Script::default());
    let file = source("output");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    session.resume();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(session.exit_code(), Some(3));
    assert_eq!(session.error(), None);
    assert!(wrote(&session, Stream::Stdout, "hello\n"));
    assert!(wrote(&session, Stream::Console, "debugger says\n"));
    assert!(wrote(&session, Stream::Stderr, "bye\n"));
    assert!(!session.output().iter().any(|o| o.text.contains("noise")));
    assert!(session.threads().is_empty() && session.frames().is_empty());
    assert_eq!(fake.requests("continue"), [(0, json!({"threadId": 1}))]);
    assert_eq!(fake.requests("disconnect").len(), 1);
}

#[test]
fn an_adapter_that_dies_ends_the_session_with_an_error() {
    let fake = Fake::start(Script {
        dies: true,
        ..Script::default()
    });
    let file = source("dies");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    session.resume();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert!(session.error().is_some());
    assert_eq!(session.exit_code(), None);
}

#[test]
fn an_expression_is_evaluated_in_the_frame_and_answered_in_the_output() {
    let fake = Fake::start(Script::default());
    let file = source("evaluate");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    session.evaluate("1 + 1");
    wait(&mut session, "the result", |s| {
        wrote(s, Stream::Console, "1 + 1 = 42\n")
    });
    assert_eq!(
        fake.requests("evaluate")[0].1,
        json!({"expression": "1 + 1", "context": "repl", "frameId": 100})
    );
}

#[test]
fn breakpoints_change_while_the_program_is_debugged() {
    let fake = Fake::start(Script::default());
    let file = source("breakpoints");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    session.set_breakpoints(&file, &at(&[4]));
    assert_eq!(session.verified(&file, 1), None);
    wait(&mut session, "the new breakpoint", |s| {
        s.verified(&file, 4) == Some(true)
    });
    assert_eq!(
        fake.requests("setBreakpoints")[1].1["breakpoints"],
        json!([{"line": 5}])
    );

    session.evaluate("unverify");
    wait(&mut session, "the breakpoint refused", |s| {
        s.verified(&file, 4) == Some(false)
    });

    session.set_breakpoints(&file, &[]);
    wait_for("the breakpoints removed", || {
        fake.requests("setBreakpoints").len() == 3
    });
    assert_eq!(
        fake.requests("setBreakpoints")[2].1["breakpoints"],
        json!([])
    );
}

#[test]
fn a_running_program_is_paused() {
    let fake = Fake::start(Script::default());
    let file = source("pause");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    session.evaluate("run");
    wait(&mut session, "running", |s| *s.state() == State::Running);
    assert!(session.frames().is_empty());
    assert!(session.stop_info().is_none());
    assert_eq!(session.thread(), Some(1));

    session.pause();
    wait_stopped(&mut session);
    assert_eq!(session.stop_info().expect("stop").reason, "pause");
    assert_eq!(fake.requests("pause"), [(0, json!({"threadId": 1}))]);
}

#[test]
fn stop_asks_the_program_to_end() {
    let fake = Fake::start(Script::default());
    let file = source("terminate");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    session.stop();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(session.error(), None);
    assert_eq!(fake.requests("terminate").len(), 1);
}

#[test]
fn stop_disconnects_an_adapter_that_cannot_terminate() {
    let fake = Fake::start(Script {
        no_terminate: true,
        ..Script::default()
    });
    let file = source("disconnect");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    session.stop();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(session.error(), None);
    assert!(fake.requests("terminate").is_empty());
    assert_eq!(fake.requests("disconnect")[0].1["terminateDebuggee"], true);
}

#[test]
fn a_child_session_gives_the_threads_and_takes_the_requests() {
    let fake = Fake::start(Script {
        parent: true,
        ..Script::default()
    });
    let file = source("child");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);
    wait(&mut session, "the names of the threads", |s| {
        s.threads().len() == 2
    });

    // The child is started as the parent was, with the configuration the adapter gave.
    assert_eq!(
        fake.commands(1)[..5],
        [
            "initialize",
            "launch",
            "setBreakpoints",
            "setExceptionBreakpoints",
            "configurationDone"
        ]
    );
    let launches = fake.requests("launch");
    assert_eq!(launches[1].0, 1);
    assert_eq!(launches[1].1["__pendingTargetId"], "7");
    assert_eq!(launches[1].1["name"], "child");
    let answer = &fake.requests("response:startDebugging")[0];
    assert_eq!((answer.0, &answer.1["success"]), (0, &json!(true)));
    assert_eq!(fake.requests("setBreakpoints").len(), 2);

    // The stop, its frames and its variables are those of the child.
    assert_eq!(session.location(), Some((file.as_path(), 2)));
    assert_eq!(fake.requests("stackTrace")[0].0, 1);
    assert_eq!(fake.requests("scopes")[0].0, 1);
    assert_eq!(session.verified(&file, 1), Some(true));
    assert!(wrote(&session, Stream::Stdout, "hello\n"));
    session.variables(1000);
    wait(&mut session, "the variables", |s| {
        s.variables(1000).is_some()
    });
    assert_eq!(fake.requests("variables")[0].0, 1);

    session.step_over();
    wait(&mut session, "the next line", |s| {
        s.location().is_some_and(|(_, line)| line == 3)
    });
    assert_eq!(fake.requests("next"), [(1, json!({"threadId": 1}))]);

    session.set_breakpoints(&file, &at(&[1]));
    wait_for("the breakpoints of both sessions", || {
        fake.requests("setBreakpoints").len() == 4
    });

    session.resume();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(fake.requests("continue")[0].0, 1);
    assert_eq!(session.exit_code(), Some(3));
    assert_eq!(session.error(), None);
}

#[test]
fn a_failed_preparation_ends_the_session_with_its_message() {
    let (release, released) = mpsc::channel::<()>();
    let prepare: Prepare = Box::new(move |progress| {
        progress("Building demo".to_string());
        let _ = released.recv();
        Err("no compiler".to_string())
    });
    let mut session = Session::start(
        "test".to_string(),
        prepare,
        HashMap::new(),
        HashMap::new(),
        Arc::new(|| {}),
    );
    wait(&mut session, "the progress", |s| {
        *s.state() == State::Starting("Building demo".to_string())
    });
    release.send(()).expect("released");
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(session.error(), Some("no compiler"));
}

#[test]
fn a_session_stopped_while_it_is_prepared_ends_at_once() {
    let (release, released) = mpsc::channel::<()>();
    let prepare: Prepare = Box::new(move |_| {
        let _ = released.recv();
        Err("too late".to_string())
    });
    let mut session = Session::start(
        "test".to_string(),
        prepare,
        HashMap::new(),
        HashMap::new(),
        Arc::new(|| {}),
    );
    session.stop();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(session.error(), None);
    drop(release);
}

#[test]
fn an_adapter_nobody_listens_for_is_an_error() {
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("socket");
        listener.local_addr().expect("address").port()
    };
    let mut session = session_of(adapter(port, json!({})), HashMap::new());
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert!(
        session
            .error()
            .is_some_and(|e| e.contains(&port.to_string()))
    );
}

// ----- With processes: this test program is started again, as the helper below.

/// What to start to run [`helper`] in a process of its own.
fn helper_command() -> (PathBuf, Vec<String>) {
    let module = module_path!().split_once("::").expect("module").1;
    let args = [&format!("{module}::helper"), "--exact", "--nocapture"];
    (
        std::env::current_exe().expect("program"),
        args.map(String::from).to_vec(),
    )
}

/// Not a test: what the processes started by the tests run, as `ATELIER_DEBUG_HELPER` says.
#[test]
fn helper() {
    match std::env::var("ATELIER_DEBUG_HELPER").as_deref() {
        Ok("adapter") => stdio_adapter(),
        Ok("print") => {
            let value = std::env::var("ATELIER_DEBUG_VALUE").unwrap_or_default();
            let dir = std::env::current_dir().unwrap_or_default();
            println!("printed {value} in {}", dir.display());
            eprintln!("complained");
        }
        Ok("exit") => {
            println!("exiting");
            std::process::exit(7);
        }
        Ok("fail") => {
            eprintln!("cannot find the debugger library");
            std::process::exit(3);
        }
        _ => {}
    }
}

/// An adapter over the standard streams; deaf, it does not leave when told to.
fn stdio_adapter() {
    let deaf = std::env::var("ATELIER_DEBUG_DEAF").is_ok();
    let mut reader = BufReader::new(std::io::stdin());
    let mut out = std::io::stdout();
    let mut send = |message: Value| {
        dap::write_message(&mut out, &message).expect("written");
        out.flush().expect("flushed");
    };
    while let Ok(Some(message)) = dap::read_message(&mut reader) {
        let command = dap::text(&message, "command");
        if command == "disconnect" && deaf {
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        let body = match command.as_str() {
            "initialize" => json!({"supportsConfigurationDoneRequest": true}),
            _ => json!({}),
        };
        send(json!({
            "seq": 0,
            "type": "response",
            "request_seq": message["seq"],
            "command": command,
            "success": true,
            "body": body,
        }));
        match command.as_str() {
            "launch" => {
                send(json!({"seq": 0, "type": "event", "event": "initialized"}));
                let said = format!(
                    "pid {} with {}\n",
                    std::process::id(),
                    dap::text(&message["arguments"], "program")
                );
                send(json!({
                    "seq": 0,
                    "type": "event",
                    "event": "output",
                    "body": {"category": "stdout", "output": said},
                }));
            }
            "disconnect" => std::process::exit(0),
            _ => {}
        }
    }
}

fn stdio_session(mode: &str, deaf: bool) -> Session {
    let (program, args) = helper_command();
    let mut env = vec![("ATELIER_DEBUG_HELPER".to_string(), mode.to_string())];
    if deaf {
        env.push(("ATELIER_DEBUG_DEAF".to_string(), "1".to_string()));
    }
    let adapter = Adapter {
        id: "fake",
        program: Some(program),
        args,
        cwd: std::env::temp_dir(),
        env,
        connection: Connection::Stdio,
        attach: false,
        arguments: json!({"program": "demo"}),
        companion: None,
    };
    session_of(adapter, HashMap::new())
}

fn alive(pid: u32) -> bool {
    if cfg!(windows) {
        let listed = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"])
            .output()
            .expect("tasklist");
        String::from_utf8_lossy(&listed.stdout).contains(&format!("\"{pid}\""))
    } else {
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success())
    }
}

/// The process of the adapter of a session that runs, as the adapter told it.
fn adapter_process(session: &mut Session) -> u32 {
    wait(session, "running", |s| {
        *s.state() == State::Running && wrote(s, Stream::Stdout, "pid ")
    });
    let said = (session.output().iter())
        .find(|o| o.text.starts_with("pid "))
        .expect("output");
    assert!(said.text.ends_with("with demo\n"), "{said:?}");
    let pid = said.text.split(' ').nth(1).expect("number");
    pid.parse().expect("number")
}

#[test]
fn an_adapter_over_its_standard_streams_leaves_with_the_session() {
    let mut session = stdio_session("adapter", false);
    let pid = adapter_process(&mut session);
    assert!(alive(pid));
    drop(session);
    wait_for("the adapter gone", || !alive(pid));
}

#[test]
fn an_adapter_that_does_not_leave_is_ended_with_the_session() {
    let mut session = stdio_session("adapter", true);
    let pid = adapter_process(&mut session);
    assert!(alive(pid));
    drop(session);
    wait_for("the adapter gone", || !alive(pid));
}

#[test]
fn stop_ends_an_adapter_that_does_not_leave() {
    let mut session = stdio_session("adapter", true);
    let pid = adapter_process(&mut session);
    session.stop();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(session.error(), None);
    assert!(!alive(pid));
}

#[test]
fn an_adapter_whose_process_dies_tells_why() {
    let mut session = stdio_session("fail", false);
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    let error = session.error().expect("error");
    assert!(
        error.contains("cannot find the debugger library"),
        "{error}"
    );
}

#[test]
fn an_adapter_that_cannot_be_started_is_an_error() {
    let mut adapter = adapter(1, json!({}));
    adapter.program = Some(PathBuf::from("atelier-no-such-debugger"));
    adapter.connection = Connection::Stdio;
    let mut session = session_of(adapter, HashMap::new());
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    let error = session.error().expect("error");
    assert!(error.contains("atelier-no-such-debugger"), "{error}");
}

#[test]
fn a_program_the_adapter_asks_for_is_run_and_its_output_shown() {
    let (program, args) = helper_command();
    let dir = source("terminal");
    let dir = dir.parent().expect("folder");
    let mut command = vec![program.to_string_lossy().into_owned()];
    command.extend(args);
    let fake = Fake::start(Script {
        terminal: Some(json!({
            "kind": "integrated",
            "title": "demo",
            "cwd": dir.to_string_lossy(),
            "args": command,
            "env": {"ATELIER_DEBUG_HELPER": "print", "ATELIER_DEBUG_VALUE": "for the adapter"},
        })),
        ..Script::default()
    });
    let mut session = session_of(adapter(fake.port, json!({})), HashMap::new());
    wait(&mut session, "the output of the program", |s| {
        wrote(s, Stream::Stdout, "printed for the adapter")
            && wrote(s, Stream::Stderr, "complained")
    });
    let name = dir.file_name().expect("name").to_string_lossy();
    assert!(wrote(&session, Stream::Stdout, name.as_ref()));
    let answer = &fake.requests("response:runInTerminal")[0].1;
    assert_eq!(answer["success"], true);
    assert!(
        answer["body"]["processId"]
            .as_u64()
            .is_some_and(|id| id > 0)
    );
}

// ----- With real adapters, by hand: `cargo test real_ -- --ignored --nocapture`, with
// ATELIER_REAL_DEBUGPY the folder `debugpy/adapter`, ATELIER_REAL_JS_DEBUG the file
// `dapDebugServer.js` of js-debug.

/// Debugs a program to its end: a stop on the line 2, a step, the variable `x`, the exit code 4.
fn real_session(adapter: Adapter, file: &Path) {
    let breakpoints = HashMap::from([(file.to_path_buf(), at(&[2]))]);
    let mut session = session_of(adapter, breakpoints);
    wait_stopped(&mut session);
    eprintln!("stop {:?}", session.stop_info());
    eprintln!("threads {:?}", session.threads());
    eprintln!("frames {:?}", session.frames());
    eprintln!("scopes {:?}", session.scopes());
    assert_eq!(session.location(), Some((file, 2)));
    assert_eq!(session.verified(file, 2), Some(true));
    let locals = session.scopes()[0].reference;
    wait(&mut session, "the variables", |s| {
        s.variables(locals).is_some()
    });
    let variables = session.variables(locals).expect("variables").to_vec();
    eprintln!("variables {variables:?}");
    assert!(variables.iter().any(|v| v.name == "x" && v.value == "1"));

    session.step_over();
    wait(&mut session, "the next line", |s| {
        s.location().is_some_and(|(_, line)| line == 3)
    });
    session.evaluate("x + 40");
    wait(&mut session, "the result", |s| {
        wrote(s, Stream::Console, "41")
    });

    session.resume();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    eprintln!("output {:?}", session.output());
    assert_eq!(session.error(), None);
    assert!(wrote(&session, Stream::Stdout, "sum 3"));
    assert_eq!(session.exit_code(), Some(4));
}

#[test]
#[ignore = "needs debugpy"]
fn real_debugpy() {
    let folder = std::env::var("ATELIER_REAL_DEBUGPY").expect("ATELIER_REAL_DEBUGPY");
    let file = source("debugpy").with_file_name("demo.py");
    std::fs::write(
        &file,
        "import sys\nx = 1\ny = x + 1\nprint('sum', x + y)\nsys.exit(4)\n",
    )
    .expect("file");
    let adapter = Adapter {
        id: "debugpy",
        program: Some(PathBuf::from("python")),
        args: vec![folder],
        cwd: std::env::temp_dir(),
        env: Vec::new(),
        connection: Connection::Stdio,
        attach: false,
        arguments: json!({
            "name": "demo",
            "type": "python",
            "request": "launch",
            "program": file.to_string_lossy(),
            "cwd": file.parent().expect("folder").to_string_lossy(),
            "console": "integratedTerminal",
        }),
        companion: None,
    };
    real_session(adapter, &file);
}

#[test]
#[ignore = "needs js-debug"]
fn real_js_debug() {
    let server = std::env::var("ATELIER_REAL_JS_DEBUG").expect("ATELIER_REAL_JS_DEBUG");
    let file = source("js-debug").with_file_name("demo.js");
    std::fs::write(
        &file,
        "const zero = 0;\nconst x = 1;\nconst y = x + 1;\nconsole.log('sum', x + y);\nprocess.exit(4);\n",
    )
    .expect("file");
    let port = {
        let listener = TcpListener::bind("127.0.0.1:0").expect("socket");
        listener.local_addr().expect("address").port()
    };
    let adapter = Adapter {
        id: "pwa-node",
        program: Some(PathBuf::from("node")),
        args: vec![server, port.to_string(), "127.0.0.1".to_string()],
        cwd: std::env::temp_dir(),
        env: Vec::new(),
        connection: Connection::Tcp {
            host: "127.0.0.1".to_string(),
            port,
        },
        attach: false,
        arguments: json!({
            "name": "demo",
            "type": "pwa-node",
            "request": "launch",
            "program": file.to_string_lossy(),
            "cwd": file.parent().expect("folder").to_string_lossy(),
            "console": "integratedTerminal",
            "outputCapture": "std",
        }),
        companion: None,
    };
    real_session(adapter, &file);
}

#[test]
fn a_breakpoint_takes_what_the_adapter_supports_of_its_settings() {
    let fake = Fake::start(Script::default());
    let file = source("conditions");
    let arguments = json!({"program": written_otherwise(&file)});
    let conditional = Breakpoint {
        line: 1,
        condition: Some("x > 2".into()),
        hit_condition: Some(">= 3".into()),
        log_message: None,
        disabled: false,
    };
    let log = Breakpoint {
        line: 4,
        log_message: Some("x is {x}".into()),
        ..Breakpoint::default()
    };
    let breakpoints = HashMap::from([(file.clone(), vec![conditional, log])]);
    let mut session = session_of(adapter(fake.port, arguments), breakpoints);
    wait_stopped(&mut session);
    // The fake adapter has no log points: the message is left out, the breakpoint stops.
    assert_eq!(
        fake.requests("setBreakpoints")[0].1["breakpoints"],
        json!([{"line": 2, "condition": "x > 2", "hitCondition": ">= 3"}, {"line": 5}])
    );
    assert_eq!(session.adapter(), Some("fake"));
    assert!(session.supports("supportsSetVariable"));
    assert!(!session.supports("supportsLogPoints"));
    let filters: Vec<&str> = session.filters().iter().map(|f| f.id.as_str()).collect();
    assert_eq!(filters, ["raised", "uncaught"]);
}

#[test]
fn the_exceptions_chosen_are_those_the_adapter_is_told() {
    let fake = Fake::start(Script::default());
    let file = source("exceptions");
    let arguments = json!({"program": written_otherwise(&file)});
    let chosen = HashMap::from([(
        "fake".to_string(),
        vec!["raised".to_string(), "gone".into()],
    )]);
    let adapter = adapter(fake.port, arguments);
    let mut session = Session::start(
        "test".to_string(),
        Box::new(move |_| Ok(adapter)),
        HashMap::new(),
        chosen,
        Arc::new(|| {}),
    );
    wait_stopped(&mut session);
    // A filter the adapter does not offer is not sent.
    assert_eq!(
        fake.requests("setExceptionBreakpoints")[0].1["filters"],
        json!(["raised"])
    );
    session.set_exceptions(vec![]);
    wait_for("the exceptions changed", || {
        fake.requests("setExceptionBreakpoints").len() == 2
    });
    assert_eq!(
        fake.requests("setExceptionBreakpoints")[1].1["filters"],
        json!([])
    );
}

#[test]
fn a_watch_is_evaluated_in_the_frame_at_each_stop() {
    let fake = Fake::start(Script::default());
    let file = source("watch");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);

    assert!(session.watch("x + 1").is_none());
    wait(&mut session, "the watch", |s| s.watch("x + 1").is_some());
    let value = session
        .watch("x + 1")
        .cloned()
        .expect("watched")
        .expect("a value");
    assert_eq!(value.value, "x + 1 = 42");
    assert_eq!(value.name, "x + 1");
    assert_eq!(
        fake.requests("evaluate")[0].1,
        json!({"expression": "x + 1", "context": "watch", "frameId": 100})
    );
    wait(&mut session, "the failed watch", |s| {
        s.watch("bad").is_some()
    });
    assert_eq!(
        session.watch("bad").cloned().expect("watched"),
        Err("bad is not defined".to_string())
    );

    // Another stop evaluates it again.
    session.step_over();
    wait(&mut session, "the next line", |s| {
        s.location().is_some_and(|(_, line)| line == 3) && !s.scopes().is_empty()
    });
    wait(&mut session, "the watch again", |s| {
        s.watch("x + 1").is_some()
    });
    let asked = fake.requests("evaluate");
    assert!(
        asked
            .iter()
            .filter(|(_, a)| a["expression"] == "x + 1")
            .count()
            >= 2
    );
}

#[test]
fn a_variable_is_given_a_new_value() {
    let fake = Fake::start(Script::default());
    let file = source("set");
    let mut session = session(&fake, &file);
    wait_stopped(&mut session);
    wait(&mut session, "the variables", |s| {
        s.variables(1000).is_some()
    });
    let x = &session.variables(1000).expect("variables")[0];
    assert_eq!(x.expression.as_deref(), Some("x"));

    session.set_variable(1000, "x", "99");
    wait(&mut session, "the new value", |s| {
        s.variables(1000).is_some_and(|v| v[0].value == "99")
    });
    assert_eq!(
        fake.requests("setVariable")[0].1,
        json!({"variablesReference": 1000, "name": "x", "value": "99"})
    );
    // A refusal is told in the output.
    session.set_variable(1000, "v", "1");
    wait(&mut session, "the refusal", |s| {
        wrote(s, Stream::Console, "unknown")
    });
}

#[test]
fn the_exit_code_of_a_program_the_ide_started_is_its_own() {
    let (program, args) = helper_command();
    let mut command = vec![program.to_string_lossy().into_owned()];
    command.extend(args);
    let fake = Fake::start(Script {
        terminal: Some(json!({
            "kind": "integrated",
            "args": command,
            "env": {"ATELIER_DEBUG_HELPER": "exit"},
        })),
        no_exit_code: true,
        ..Script::default()
    });
    let mut session = session_of(adapter(fake.port, json!({})), HashMap::new());
    wait(&mut session, "the program", |s| {
        wrote(s, Stream::Stdout, "exiting")
    });
    wait_stopped(&mut session);
    session.resume();
    wait(&mut session, "ended", |s| *s.state() == State::Ended);
    assert_eq!(session.exit_code(), Some(7));
    assert_eq!(session.error(), None);
}
