//! What a debug session shows: the threads of the program, the frames of the stopped one, the
//! variables of a frame and what the program wrote. Plain data, shared by the session, which
//! fills it, and by the Debug window, which draws it.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Where a session is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// Before the program runs, with what is going on (installing the adapter, building…).
    Starting(String),
    Running,
    /// Stopped on a breakpoint, a step, a pause or an exception.
    Stopped,
    /// The program ended, or could not be started (see `Session::error`).
    Ended,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub id: i64,
    pub name: String,
}

/// A frame of the stack of the stopped thread, the innermost first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    /// The source file, when the adapter knows one that is on the disk.
    pub path: Option<PathBuf>,
    /// 0-based.
    pub line: usize,
    pub column: usize,
}

/// A group of variables of a frame (locals, globals…).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scope {
    pub name: String,
    /// What to ask the variables of the scope with.
    pub reference: i64,
    /// Costly to read: not opened until asked.
    pub expensive: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variable {
    pub name: String,
    pub value: String,
    /// Its type, when the adapter gives one.
    pub kind: Option<String>,
    /// What to ask its children with; 0 when it has none.
    pub reference: i64,
    /// The expression that gives it, when the adapter tells one (for a watch).
    pub expression: Option<String>,
}

/// A line breakpoint: where it is, and what it does there besides stopping.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Breakpoint {
    /// 0-based.
    pub line: usize,
    /// The program stops only when this expression is true.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub condition: Option<String>,
    /// The program stops only after so many hits, as the adapter reads it (`5`, `>= 5`, `% 2`…).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hit_condition: Option<String>,
    /// The program does not stop: this message is written, `{expression}` replaced by its value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log_message: Option<String>,
    /// Kept, with its settings, but off: the adapter is not told of it, the program does not
    /// stop there. Its dot is hollow.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub disabled: bool,
}

impl Breakpoint {
    /// A plain breakpoint of a line.
    pub fn at(line: usize) -> Self {
        Self {
            line,
            ..Self::default()
        }
    }

    /// Whether it only stops: no condition, no hit count, no message.
    pub fn is_plain(&self) -> bool {
        self.condition.is_none() && self.hit_condition.is_none() && self.log_message.is_none()
    }

    /// The same settings at another line.
    #[cfg(test)]
    pub fn moved(&self, line: usize) -> Self {
        Self {
            line,
            ..self.clone()
        }
    }
}

/// A kind of exception the adapter can stop on (`exceptionBreakpointFilters`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Filter {
    /// As the protocol names it: `uncaught`, `raised`, `rust_panic`…
    pub id: String,
    pub label: String,
    /// On unless the user said otherwise.
    pub default: bool,
}

/// What a watch shows: its value, or why it could not be evaluated.
pub type Watched = Result<Variable, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    /// What the debugger says, and the results of the expressions evaluated.
    Console,
    Stdout,
    Stderr,
}

/// A piece of what the program or the debugger wrote; it may hold several lines, or a part of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Output {
    pub stream: Stream,
    pub text: String,
}

/// Why the program stopped.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stop {
    /// As the protocol names it: `breakpoint`, `step`, `pause`, `exception`, `entry`…
    pub reason: String,
    /// The text of the adapter, e.g. the message of the exception.
    pub description: Option<String>,
    pub thread: Option<i64>,
}
