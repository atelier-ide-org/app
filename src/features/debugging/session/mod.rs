//! A debug session: one program being debugged, from the start of its adapter to its end.
//!
//! The session never blocks the interface: the adapter is prepared and spoken to on threads
//! ([`engine`]), and [`Session::poll`] takes what they told, once per frame.

mod dap;
mod engine;
mod link;
pub(crate) mod process;

use super::{
    adapters::Adapter,
    model::{Breakpoint, Filter, Frame, Output, Scope, State, Stop, Thread, Variable, Watched},
};
use engine::{Command, Event, Msg};
use serde_json::Value;
use std::{
    collections::{HashMap, hash_map::Entry},
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, Sender, TryRecvError},
    },
};

/// Gets the adapter and what to ask it (`adapters::prepare`), on a thread of the session. It is
/// given what to tell the progress with. The error is a message for the user.
pub type Prepare = Box<dyn FnOnce(&dyn Fn(String)) -> Result<Adapter, String> + Send>;

/// The most pieces of output kept: the oldest go first.
const OUTPUT: usize = 100_000;

pub struct Session {
    title: String,
    state: State,
    error: Option<String>,
    exit_code: Option<i64>,
    revision: u64,
    commands: Sender<Msg>,
    events: Receiver<Event>,
    threads: Vec<Thread>,
    thread: Option<i64>,
    stop: Option<Stop>,
    frames: Vec<Frame>,
    frame: usize,
    scopes: Vec<Scope>,
    /// The variables asked for, by reference; none until the adapter answered.
    variables: HashMap<i64, Option<Vec<Variable>>>,
    output: Vec<Output>,
    /// Whether each breakpoint could be placed, by line, for each file (its [`key`]).
    verified: HashMap<String, HashMap<usize, bool>>,
    /// The watches asked for in the selected frame; none until the adapter answered.
    watched: HashMap<String, Option<Watched>>,
    /// The `adapterID` of the adapter, once it is started.
    adapter: Option<String>,
    capabilities: Value,
    filters: Vec<Filter>,
}

/// What a path is compared with: adapters do not all write the case and the separators of a
/// Windows path the way the IDE does.
fn key(path: &Path) -> String {
    let text = crate::project::simplify(path)
        .to_string_lossy()
        .into_owned();
    if cfg!(windows) {
        text.replace('/', "\\").to_lowercase()
    } else {
        text
    }
}

impl Session {
    /// Starts a session and returns at once. `breakpoints` are those of each file (simplified
    /// paths); `exceptions` the kinds of exception to stop on, by `adapterID`, for the adapters
    /// the user chose for; `repaint` is called, from any thread, each time there is something
    /// new to [`Session::poll`].
    pub fn start(
        title: String,
        prepare: Prepare,
        breakpoints: HashMap<PathBuf, Vec<Breakpoint>>,
        exceptions: HashMap<String, Vec<String>>,
        repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        let (commands, events) = engine::start(prepare, breakpoints, exceptions, repaint);
        Self {
            title,
            state: State::Starting(tr!("debugging.session.preparing").to_string()),
            error: None,
            exit_code: None,
            revision: 0,
            commands,
            events,
            threads: Vec::new(),
            thread: None,
            stop: None,
            frames: Vec::new(),
            frame: 0,
            scopes: Vec::new(),
            variables: HashMap::new(),
            output: Vec::new(),
            verified: HashMap::new(),
            watched: HashMap::new(),
            adapter: None,
            capabilities: Value::Null,
            filters: Vec::new(),
        }
    }

    /// Takes what happened since the last call. True when something changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        loop {
            match self.events.try_recv() {
                Ok(event) => self.apply(event),
                // Its thread is gone without a word.
                Err(TryRecvError::Disconnected) if self.state != State::Ended => {
                    self.apply(Event::Ended(Some(
                        tr!("debugging.session.adapter_stopped").to_string(),
                    )));
                }
                Err(_) => break,
            }
            changed = true;
        }
        if changed {
            self.revision += 1;
        }
        changed
    }

    fn apply(&mut self, event: Event) {
        match event {
            Event::State(state) => self.state = state,
            Event::Threads(threads) => self.threads = threads,
            Event::Stack { thread, stop } => {
                self.thread = thread;
                self.stop = stop;
                self.clear_stack();
            }
            Event::Frames(frames) => {
                self.frames = frames;
                self.frame = 0;
                self.scopes.clear();
            }
            Event::Scopes { frame, scopes } => {
                self.frame = frame;
                self.scopes = scopes;
                self.watched.clear();
            }
            Event::Variables(reference, variables) => {
                self.variables.insert(reference, Some(variables));
            }
            Event::Watched(expression, value) => {
                if let Some(slot) = self.watched.get_mut(&expression) {
                    *slot = Some(value);
                }
            }
            Event::Changed => {
                self.variables.clear();
                self.watched.clear();
            }
            Event::Adapter {
                id,
                capabilities,
                filters,
            } => {
                self.adapter = Some(id);
                self.capabilities = capabilities;
                self.filters = filters;
            }
            Event::Output(output) => {
                self.output.push(output);
                if self.output.len() > OUTPUT {
                    self.output.drain(..OUTPUT / 10);
                }
            }
            Event::Verified(file, lines) => {
                self.verified.insert(file, lines);
            }
            Event::Exited(code) => self.exit_code = Some(code),
            Event::Ended(error) => {
                self.state = State::Ended;
                self.error = error;
                self.threads.clear();
                self.thread = None;
                self.stop = None;
                self.clear_stack();
            }
        }
    }

    fn clear_stack(&mut self) {
        self.frames.clear();
        self.frame = 0;
        self.scopes.clear();
        self.variables.clear();
        self.watched.clear();
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(Msg::Command(command));
    }

    /// Goes up with every change of what the session shows.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Why the session could not start, or what broke it.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The exit code of the program, once it ended and the adapter told it.
    pub fn exit_code(&self) -> Option<i64> {
        self.exit_code
    }

    /// The breakpoints of a file changed: these are all of them.
    pub fn set_breakpoints(&mut self, path: &Path, breakpoints: &[Breakpoint]) {
        if let Some(known) = self.verified.get_mut(&key(path)) {
            let before = known.len();
            known.retain(|line, _| breakpoints.iter().any(|b| b.line == *line));
            if known.len() != before {
                self.revision += 1;
            }
        }
        self.send(Command::Breakpoints(
            path.to_path_buf(),
            breakpoints.to_vec(),
        ));
    }

    /// The `adapterID` of the adapter, once it is started.
    pub fn adapter(&self) -> Option<&str> {
        self.adapter.as_deref()
    }

    /// Whether the adapter has a capability (`supportsSetVariable`…).
    pub fn supports(&self, capability: &str) -> bool {
        self.capabilities[capability] == true
    }

    /// The kinds of exception the adapter stops on, as it offers them.
    pub fn filters(&self) -> &[Filter] {
        &self.filters
    }

    /// The kinds of exception to stop on changed: these are the filters that are on.
    pub fn set_exceptions(&mut self, filters: Vec<String>) {
        self.send(Command::Exceptions(filters));
    }

    /// Whether the adapter could place the breakpoint of this line; none while it has not said.
    pub fn verified(&self, path: &Path, line: usize) -> Option<bool> {
        self.verified.get(&key(path))?.get(&line).copied()
    }

    pub fn resume(&mut self) {
        self.send(Command::Resume);
    }

    pub fn pause(&mut self) {
        self.send(Command::Pause);
    }

    pub fn step_over(&mut self) {
        self.send(Command::StepOver);
    }

    pub fn step_into(&mut self) {
        self.send(Command::StepInto);
    }

    pub fn step_out(&mut self) {
        self.send(Command::StepOut);
    }

    /// Ends the program and the adapter. The state becomes `Ended` once they are gone.
    pub fn stop(&mut self) {
        self.send(Command::Stop);
    }

    /// Why the program is stopped.
    pub fn stop_info(&self) -> Option<&Stop> {
        self.stop.as_ref()
    }

    pub fn threads(&self) -> &[Thread] {
        &self.threads
    }

    /// The thread whose frames are shown.
    pub fn thread(&self) -> Option<i64> {
        self.thread
    }

    pub fn select_thread(&mut self, id: i64) {
        if self.thread == Some(id) || !self.threads.iter().any(|t| t.id == id) {
            return;
        }
        self.thread = Some(id);
        self.stop = None;
        self.clear_stack();
        self.revision += 1;
        self.send(Command::SelectThread(id));
    }

    /// The frames of the selected thread, the innermost first; empty while it runs.
    pub fn frames(&self) -> &[Frame] {
        &self.frames
    }

    /// The index of the selected frame in [`Session::frames`].
    pub fn frame(&self) -> usize {
        self.frame
    }

    pub fn select_frame(&mut self, index: usize) {
        if index == self.frame || index >= self.frames.len() {
            return;
        }
        self.frame = index;
        self.scopes.clear();
        self.watched.clear();
        self.revision += 1;
        self.send(Command::SelectFrame(index));
    }

    /// The scopes of the selected frame.
    pub fn scopes(&self) -> &[Scope] {
        &self.scopes
    }

    /// The variables of a scope or the children of a variable. None until the adapter answered:
    /// the first call asks, and `poll` tells when they are there.
    pub fn variables(&mut self, reference: i64) -> Option<&[Variable]> {
        if self.state != State::Stopped {
            return None;
        }
        if let Entry::Vacant(asked) = self.variables.entry(reference) {
            asked.insert(None);
            self.send(Command::Variables(reference));
        }
        self.variables.get(&reference)?.as_deref()
    }

    /// The value of a watch in the selected frame. None until the adapter answered: the first
    /// call asks, and `poll` tells when it is there.
    pub fn watch(&mut self, expression: &str) -> Option<&Watched> {
        if self.state != State::Stopped || self.scopes.is_empty() {
            return None;
        }
        if !self.watched.contains_key(expression) {
            self.watched.insert(expression.to_string(), None);
            self.send(Command::Watch(expression.to_string()));
        }
        self.watched.get(expression)?.as_ref()
    }

    /// Gives a variable a new value: `reference` is the one of the scope or the variable that
    /// holds it. The variables are read again once it is done; a refusal goes to the output.
    pub fn set_variable(&mut self, reference: i64, name: &str, value: &str) {
        self.send(Command::SetVariable {
            reference,
            name: name.to_string(),
            value: value.to_string(),
        });
    }

    /// Evaluates an expression in the selected frame; the result goes to the output.
    pub fn evaluate(&mut self, expression: &str) {
        self.send(Command::Evaluate(expression.to_string()));
    }

    /// Everything the program and the debugger wrote, in order.
    pub fn output(&self) -> &[Output] {
        &self.output
    }

    /// Where the selected frame is: its file and its 0-based line.
    pub fn location(&self) -> Option<(&Path, usize)> {
        let frame = self.frames.get(self.frame)?;
        Some((frame.path.as_deref()?, frame.line))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.send(Command::Drop);
    }
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/session/mod_tests.rs"]
mod tests;
