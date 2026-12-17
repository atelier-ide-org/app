//! Debugging the programs of the project, through the Debug Adapter Protocol: breakpoints in
//! the gutter of the editor, and the Debug tool window (Alt+5) with the frames, the variables
//! and the output of the program.

// Until every part is written.
#![allow(dead_code)]

pub mod adapters;
pub mod breakpoints;
pub mod model;
pub mod session;
mod view;

use crate::plugins::builtin::{BuiltinPlugin, Dock, ToolWindow};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "debugging.debug",
    title: crate::i18n::Text("debugging.debug"),
    icon: "debug",
    dock: Dock::Bottom,
    shortcut: "Alt+5",
}];

#[derive(Default)]
pub struct DebuggingPlugin {
    breakpoints: breakpoints::Breakpoints,
    session: Option<session::Session>,
}

impl BuiltinPlugin for DebuggingPlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        "debugging"
    }
    fn name(&self) -> &'static str {
        tr!("debugging.debug")
    }
    fn description(&self) -> &'static str {
        tr!("debugging.description")
    }
    fn icon(&self) -> &'static str {
        "debug"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }
}
