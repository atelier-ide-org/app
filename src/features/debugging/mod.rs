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

use crate::plugins::builtin::{
    BreakMark, BreakState, BuiltinPlugin, Command, Dock, Host, ToolWindow,
};
use crate::project::simplify;
use adapters::{Config, Target};
use breakpoints::Breakpoints;
use eframe::egui;
use model::State;
use session::Session;
use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "debugging.debug",
    title: crate::i18n::Text("debugging.debug"),
    icon: "debug",
    dock: Dock::Bottom,
    shortcut: "Alt+5",
}];

/// Where the program is stopped: the thread, the index of the frame, its file and its line.
type Place = (Option<i64>, usize, Option<(PathBuf, usize)>);

#[derive(Default)]
pub struct DebuggingPlugin {
    root: PathBuf,
    ctx: egui::Context,
    breakpoints: Breakpoints,
    session: Option<Session>,
    /// What was debugged last, for Rerun.
    last: Option<Target>,
    /// The place the editor was last taken to; none while the program runs.
    shown: Option<Place>,
    /// The end of the session was seen: why it could not start is told once.
    over: bool,
    view: view::View,
}

impl DebuggingPlugin {
    /// The session, while its program is not over.
    fn live(&mut self) -> Option<&mut Session> {
        (self.session.as_mut()).filter(|s| *s.state() != State::Ended)
    }

    fn state(&self) -> Option<&State> {
        self.session.as_ref().map(Session::state)
    }

    fn is_live(&self) -> bool {
        self.state().is_some_and(|s| *s != State::Ended)
    }

    fn is_stopped(&self) -> bool {
        self.state() == Some(&State::Stopped)
    }

    /// Stops the session and forgets it.
    fn end(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.stop();
        }
        self.shown = None;
    }

    /// Debugs the run configuration chosen in the run widget, else the active file.
    fn debug(&mut self, host: &mut dyn Host) {
        // A file that could not be saved would be debugged as it was: the save says why.
        if !host.save_files() {
            return;
        }
        self.start(target(host), host);
    }

    fn rerun(&mut self, host: &mut dyn Host) {
        if let Some(target) = self.last.clone()
            && host.save_files()
        {
            self.start(target, host);
        }
    }

    fn start(&mut self, target: Target, host: &mut dyn Host) {
        if !adapters::supports(&target) {
            let text = tr!("debugging.not_supported").to_string();
            host.balloon(tr!("debugging.debug"), text, true);
            return;
        }
        self.end();
        self.over = false;
        self.view.reset();
        let ctx = self.ctx.clone();
        let asked = target.clone();
        self.session = Some(Session::start(
            adapters::title(&target),
            Box::new(move |progress| adapters::prepare(&asked, progress)),
            self.breakpoints.all().clone(),
            Arc::new(move || ctx.request_repaint()),
        ));
        self.last = Some(target);
        host.show_tool_window(&TOOL_WINDOWS[0]);
    }

    /// Takes what the session told, and follows the program in the editor: each new stop, and
    /// each other frame chosen, opens its file at its line, once.
    fn poll(&mut self, host: &mut dyn Host) {
        let Some(session) = &mut self.session else {
            return;
        };
        session.poll();
        match session.state() {
            State::Stopped => {
                let at = session
                    .location()
                    .map(|(path, line)| (path.to_path_buf(), line));
                let place = (session.thread(), session.frame(), at);
                if self.shown.as_ref() != Some(&place) {
                    if let Some((path, line)) = &place.2 {
                        host.open_at(path.clone(), *line, 0, 0);
                    }
                    host.show_tool_window(&TOOL_WINDOWS[0]);
                    self.shown = Some(place);
                }
            }
            State::Ended => {
                self.shown = None;
                if !std::mem::replace(&mut self.over, true)
                    && let Some(error) = session.error().filter(|e| !e.is_empty())
                {
                    host.balloon(tr!("debugging.debug"), error.to_string(), true);
                }
            }
            State::Starting(_) | State::Running => self.shown = None,
        }
    }

    /// Lets the stopped program go on with `how`; where it stops next is shown, even if it is
    /// the same place.
    fn go(&mut self, how: fn(&mut Session)) {
        if !self.is_stopped() {
            return;
        }
        if let Some(session) = &mut self.session {
            how(session);
        }
        self.shown = None;
    }

    fn stop(&mut self) {
        if let Some(session) = self.live() {
            session.stop();
        }
    }

    fn pause(&mut self) {
        if let Some(session) = self.live().filter(|s| *s.state() == State::Running) {
            session.pause();
        }
    }

    /// Sets or removes the breakpoint of a line (0-based), and tells the program being debugged.
    fn toggle(&mut self, path: &Path, line: usize) {
        let path = simplify(path);
        self.breakpoints.toggle(&path, line);
        self.tell(&path);
    }

    /// Gives the live session the breakpoints of `path` (simplified) as they are now.
    fn tell(&mut self, path: &Path) {
        let Self {
            session,
            breakpoints,
            ..
        } = self;
        if let Some(session) = session.as_mut().filter(|s| *s.state() != State::Ended) {
            session.set_breakpoints(path, breakpoints.lines(path));
        }
    }

    fn toggle_at_caret(&mut self, host: &mut dyn Host) {
        let caret = host
            .editor_state()
            .and_then(|s| Some((s.path?, s.line.saturating_sub(1))));
        if let Some((path, line)) = caret {
            self.toggle(&path, line);
        }
    }
}

/// What Debug debugs now: the run configuration chosen, else the active file, with the line of
/// the caret.
fn target(host: &dyn Host) -> Target {
    let editor = host.editor_state();
    let line = (editor.as_ref())
        .filter(|e| e.path.is_some())
        .map(|e| e.line.saturating_sub(1));
    let file = editor.and_then(|e| e.path).or_else(|| host.active_file());
    Target {
        root: simplify(host.root()),
        config: (host.selected_run()).map(|(name, command, dir)| Config { name, command, dir }),
        file: file.as_deref().map(simplify),
        line,
    }
}

/// Whether two simplified paths name the same file; Windows does not tell the cases apart.
fn same_file(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    let plain = |path: &Path| path.to_string_lossy().replace('/', "\\");
    cfg!(windows) && plain(a).eq_ignore_ascii_case(&plain(b))
}

fn command(id: &'static str, key: &'static str, keys: &str) -> Command {
    let name = crate::i18n::t(key);
    Command {
        id,
        label: match keys {
            "" => name.to_string(),
            keys => format!("{name}  {}", crate::i18n::shortcut(keys)),
        },
    }
}

impl Drop for DebuggingPlugin {
    fn drop(&mut self) {
        self.end();
    }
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

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.ctx = ctx.clone();
        if self.root != host.root() {
            // The program of another project: its session ends with it.
            self.end();
            self.root = host.root().to_path_buf();
            self.breakpoints = Breakpoints::load(&crate::cli::data_dir(), &simplify(&self.root));
            self.last = None;
            self.view.reset();
        }
        self.poll(host);
    }

    fn shortcuts(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        use egui::{Key, Modifiers};
        // The modifiers exactly: F8 alone is not Shift+F8.
        let pressed = |modifiers: Modifiers, key| {
            ctx.input_mut(|i| i.modifiers.matches_exact(modifiers) && i.consume_key(modifiers, key))
        };
        if pressed(Modifiers::ALT, Key::Num5) {
            host.show_tool_window(&TOOL_WINDOWS[0]);
        }
        if pressed(Modifiers::SHIFT, Key::F9) {
            self.debug(host);
        }
        if pressed(Modifiers::COMMAND, Key::F8) {
            self.toggle_at_caret(host);
        }
        // The keys below mean something else while nothing is debugged.
        if self.is_live() && pressed(Modifiers::COMMAND, Key::F2) {
            self.stop();
        }
        if !self.is_stopped() {
            return;
        }
        if pressed(Modifiers::NONE, Key::F8) {
            self.go(Session::step_over);
        }
        if pressed(Modifiers::NONE, Key::F7) {
            self.go(Session::step_into);
        }
        if pressed(Modifiers::SHIFT, Key::F8) {
            self.go(Session::step_out);
        }
        if pressed(Modifiers::NONE, Key::F9) {
            self.go(Session::resume);
        }
    }

    fn commands(&self) -> Vec<Command> {
        let mut all = vec![
            command("debug", "debugging.start", "Shift+F9"),
            command(
                "toggle_breakpoint",
                "debugging.toggle_breakpoint",
                "Ctrl+F8",
            ),
        ];
        if self.last.is_some() {
            all.push(command("rerun", "debugging.rerun", ""));
        }
        match self.state() {
            Some(State::Stopped) => all.extend([
                command("resume", "debugging.resume", "F9"),
                command("step_over", "debugging.step_over", "F8"),
                command("step_into", "debugging.step_into", "F7"),
                command("step_out", "debugging.step_out", "Shift+F8"),
            ]),
            Some(State::Running) => all.push(command("pause", "debugging.pause", "")),
            _ => {}
        }
        if self.is_live() {
            all.push(command("stop", "debugging.stop", "Ctrl+F2"));
        }
        all
    }

    fn run_command(&mut self, id: &str, host: &mut dyn Host) {
        match id {
            "debug" => self.debug(host),
            "rerun" => self.rerun(host),
            "stop" => self.stop(),
            "resume" => self.go(Session::resume),
            "pause" => self.pause(),
            "step_over" => self.go(Session::step_over),
            "step_into" => self.go(Session::step_into),
            "step_out" => self.go(Session::step_out),
            "toggle_breakpoint" => self.toggle_at_caret(host),
            _ => {}
        }
    }

    fn gutter_commands(&self, path: &Path) -> Vec<Command> {
        let mut all = vec![command(
            "toggle_breakpoint",
            "debugging.toggle_breakpoint",
            "Ctrl+F8",
        )];
        let file = Target {
            root: simplify(&self.root),
            config: None,
            file: Some(simplify(path)),
            line: None,
        };
        if adapters::supports(&file) {
            all.push(command("debug", "debugging.start", "Shift+F9"));
        }
        all
    }

    fn breakpoints(&mut self, path: &Path, text: &str) -> Vec<BreakMark> {
        let path = &simplify(path);
        if self.breakpoints.follow(path, text) {
            self.tell(path);
        }
        let session = self.session.as_ref().filter(|_| self.is_live());
        (self.breakpoints.lines(path).iter())
            .map(|&line| BreakMark {
                line,
                state: match session.and_then(|s| s.verified(path, line)) {
                    Some(true) => BreakState::Verified,
                    Some(false) => BreakState::Unverified,
                    None => BreakState::Set,
                },
            })
            .collect()
    }

    fn toggle_breakpoint(&mut self, path: &Path, line: usize, _host: &mut dyn Host) {
        self.toggle(path, line);
    }

    fn execution_line(&self, path: &Path) -> Option<usize> {
        let session = self.session.as_ref().filter(|_| self.is_stopped())?;
        let (file, line) = session.location()?;
        same_file(file, &simplify(path)).then_some(line)
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let again = self.last.is_some();
        match self.view.show(ui, self.session.as_mut(), again) {
            Some(view::Action::Rerun) => self.rerun(host),
            Some(view::Action::Stop) => self.stop(),
            Some(view::Action::Resume) => self.go(Session::resume),
            Some(view::Action::Pause) => self.pause(),
            Some(view::Action::StepOver) => self.go(Session::step_over),
            Some(view::Action::StepInto) => self.go(Session::step_into),
            Some(view::Action::StepOut) => self.go(Session::step_out),
            Some(view::Action::SelectThread(id)) => {
                if let Some(session) = self.live() {
                    session.select_thread(id);
                }
            }
            Some(view::Action::SelectFrame(index)) => {
                let Some(session) = self.live() else {
                    return;
                };
                // The frame that is already chosen is shown again in the editor.
                let again = session.frame() == index;
                session.select_frame(index);
                if again {
                    self.shown = None;
                }
            }
            Some(view::Action::Evaluate(expression)) => {
                if let Some(session) = self.live().filter(|s| *s.state() == State::Stopped) {
                    session.evaluate(&expression);
                }
            }
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/debugging/mod_tests.rs"]
mod tests;
