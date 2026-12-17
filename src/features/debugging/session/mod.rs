//! A debug session: one program being debugged, from the start of its adapter to its end.
//!
//! The session never blocks the interface: the adapter is prepared and spoken to on threads,
//! and [`Session::poll`] takes what they told, once per frame.

use super::{
    adapters::Adapter,
    model::{Frame, Output, Scope, State, Stop, Thread, Variable},
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

/// Gets the adapter and what to ask it (`adapters::prepare`), on a thread of the session. It is
/// given what to tell the progress with. The error is a message for the user.
pub type Prepare = Box<dyn FnOnce(&dyn Fn(String)) -> Result<Adapter, String> + Send>;

pub struct Session {
    title: String,
    state: State,
}

impl Session {
    /// Starts a session and returns at once. `breakpoints` are the 0-based lines of each file
    /// (simplified paths) that have a breakpoint; `repaint` is called, from any thread, each time
    /// there is something new to [`Session::poll`].
    pub fn start(
        title: String,
        _prepare: Prepare,
        _breakpoints: HashMap<PathBuf, Vec<usize>>,
        _repaint: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self {
            title,
            state: State::Ended,
        }
    }

    /// Takes what happened since the last call. True when something changed.
    pub fn poll(&mut self) -> bool {
        false
    }

    /// Goes up with every change of what the session shows.
    pub fn revision(&self) -> u64 {
        0
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    /// Why the session could not start, or what broke it.
    pub fn error(&self) -> Option<&str> {
        None
    }

    /// The exit code of the program, once it ended and the adapter told it.
    pub fn exit_code(&self) -> Option<i64> {
        None
    }

    /// The breakpoints of a file changed: these are all of its lines (0-based) that have one.
    pub fn set_breakpoints(&mut self, _path: &Path, _lines: &[usize]) {}

    /// Whether the adapter could place the breakpoint of this line; none while it has not said.
    pub fn verified(&self, _path: &Path, _line: usize) -> Option<bool> {
        None
    }

    pub fn resume(&mut self) {}
    pub fn pause(&mut self) {}
    pub fn step_over(&mut self) {}
    pub fn step_into(&mut self) {}
    pub fn step_out(&mut self) {}
    /// Ends the program and the adapter. The state becomes `Ended` once they are gone.
    pub fn stop(&mut self) {}

    /// Why the program is stopped.
    pub fn stop_info(&self) -> Option<&Stop> {
        None
    }

    pub fn threads(&self) -> &[Thread] {
        &[]
    }

    /// The thread whose frames are shown.
    pub fn thread(&self) -> Option<i64> {
        None
    }

    pub fn select_thread(&mut self, _id: i64) {}

    /// The frames of the selected thread, the innermost first; empty while it runs.
    pub fn frames(&self) -> &[Frame] {
        &[]
    }

    /// The index of the selected frame in [`Session::frames`].
    pub fn frame(&self) -> usize {
        0
    }

    pub fn select_frame(&mut self, _index: usize) {}

    /// The scopes of the selected frame.
    pub fn scopes(&self) -> &[Scope] {
        &[]
    }

    /// The variables of a scope or the children of a variable. None until the adapter answered:
    /// the first call asks, and `poll` tells when they are there.
    pub fn variables(&mut self, _reference: i64) -> Option<&[Variable]> {
        None
    }

    /// Evaluates an expression in the selected frame; the result goes to the output.
    pub fn evaluate(&mut self, _expression: &str) {}

    /// Everything the program and the debugger wrote, in order.
    pub fn output(&self) -> &[Output] {
        &[]
    }

    /// Where the selected frame is: its file and its 0-based line.
    pub fn location(&self) -> Option<(&Path, usize)> {
        None
    }
}
