//! Debugging the programs of the project, through the Debug Adapter Protocol: breakpoints in
//! the gutter of the editor, and the Debug tool window (Alt+5) with the frames, the variables
//! and the output of the program.

pub mod adapters;
pub mod breakpoints;
mod dialogs;
pub mod model;
pub mod session;
pub mod settings;
mod view;

use crate::plugins::builtin::{
    BreakKind, BreakMark, BreakState, BuiltinPlugin, Command, Dock, Host, ToolWindow,
};
use crate::project::simplify;
use adapters::{Config, Target, attach::Attach};
use breakpoints::Breakpoints;
use dialogs::{AttachDialog, BreakpointsDialog, Change};
use eframe::egui;
use model::State;
use session::Session;
use settings::Settings;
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

/// What a session debugged, to debug it again.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Debuggee {
    /// A program started for the session.
    Target(Target),
    /// A program that was already running.
    Attach(Attach),
}

#[derive(Default)]
pub struct DebuggingPlugin {
    root: PathBuf,
    ctx: egui::Context,
    breakpoints: Breakpoints,
    /// The watches and the kinds of exception to stop on.
    settings: Settings,
    session: Option<Session>,
    /// What was debugged last, for Rerun.
    last: Option<Debuggee>,
    /// The place the editor was last taken to; none while the program runs.
    shown: Option<Place>,
    /// The end of the session was seen: why it could not start is told once.
    over: bool,
    view: view::View,
    breakpoints_dialog: Option<BreakpointsDialog>,
    attach_dialog: Option<AttachDialog>,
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
        self.start(Debuggee::Target(target(host)), host);
    }

    fn rerun(&mut self, host: &mut dyn Host) {
        if let Some(last) = self.last.clone()
            && host.save_files()
        {
            self.start(last, host);
        }
    }

    fn start(&mut self, debuggee: Debuggee, host: &mut dyn Host) {
        if let Debuggee::Target(target) = &debuggee
            && !adapters::supports(target)
        {
            let text = tr!("debugging.not_supported").to_string();
            host.balloon(tr!("debugging.debug"), text, true);
            return;
        }
        self.end();
        self.over = false;
        self.view.reset();
        let ctx = self.ctx.clone();
        let (title, prepare): (String, session::Prepare) = match debuggee.clone() {
            Debuggee::Target(target) => (
                adapters::title(&target),
                Box::new(move |progress| adapters::prepare(&target, progress)),
            ),
            Debuggee::Attach(what) => {
                let root = simplify(host.root());
                (
                    what.title(),
                    Box::new(move |progress| adapters::attach::prepare(&what, &root, progress)),
                )
            }
        };
        self.session = Some(Session::start(
            title,
            prepare,
            self.breakpoints.all().clone(),
            self.settings.chosen(),
            Arc::new(move || ctx.request_repaint()),
        ));
        self.last = Some(debuggee);
        host.show_tool_window(&TOOL_WINDOWS[0]);
    }

    /// Takes what the session told, and follows the program in the editor: each new stop, and
    /// each other frame chosen, opens its file at its line, once.
    fn poll(&mut self, host: &mut dyn Host) {
        let Some(session) = &mut self.session else {
            return;
        };
        session.poll();
        // The kinds of exception of the adapter, for the Breakpoints dialog.
        if let Some(adapter) = session.adapter()
            && !session.filters().is_empty()
        {
            self.settings.learn(adapter, session.filters().to_vec());
        }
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
            session.set_breakpoints(path, breakpoints.get(path));
        }
    }

    /// The breakpoint at the caret is edited in the Breakpoints dialog; without one, the dialog
    /// shows them all.
    fn edit_at_caret(&mut self, host: &mut dyn Host) {
        let caret = host
            .editor_state()
            .and_then(|s| Some((simplify(&s.path?), s.line.saturating_sub(1))));
        let at = caret.as_ref().map(|(path, line)| (path.as_path(), *line));
        self.breakpoints_dialog = Some(BreakpointsDialog::open(&self.breakpoints, at));
    }

    /// Applies what was changed in the Breakpoints dialog.
    fn apply(&mut self, change: Change, host: &mut dyn Host) {
        match change {
            Change::Update(path, breakpoint) => {
                if self.breakpoints.update(&path, breakpoint) {
                    self.tell(&path);
                }
            }
            Change::Remove(path, line) => {
                if self.breakpoints.at(&path, line).is_some() {
                    self.toggle(&path, line);
                }
            }
            Change::Exception(adapter, filter, on) => {
                self.settings.set_exception(&adapter, &filter, on);
                let chosen = self.settings.chosen();
                if let Some(session) = self.live()
                    && let Some(filters) = session.adapter().and_then(|a| chosen.get(a)).cloned()
                {
                    session.set_exceptions(filters);
                }
            }
            Change::Show(path, line) => host.open_at(path, line, 0, 0),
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

/// How the dot of a breakpoint looks: a log point does not stop, a conditional one not always.
fn kind_of(breakpoint: &model::Breakpoint) -> BreakKind {
    if breakpoint.log_message.is_some() {
        BreakKind::Log
    } else if breakpoint.is_plain() {
        BreakKind::Line
    } else {
        BreakKind::Conditional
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

    fn services(&self) -> Vec<crate::features::services::Item> {
        use crate::features::services::{Item, State as Service};
        let Some(session) = &self.session else {
            return Vec::new();
        };
        let state = match session.state() {
            State::Starting(_) | State::Running => Service::Running,
            State::Stopped => Service::Paused,
            State::Ended => Service::Stopped,
        };
        vec![Item {
            group: tr!("debugging.debug"),
            icon: "debug",
            label: session.title().to_string(),
            state,
            run: None,
            tool: Some(&TOOL_WINDOWS[0]),
        }]
    }

    fn update(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        self.ctx = ctx.clone();
        if self.root != host.root() {
            // The program of another project: its session ends with it.
            self.end();
            self.root = host.root().to_path_buf();
            self.breakpoints = Breakpoints::load(&crate::cli::data_dir(), &simplify(&self.root));
            self.settings = Settings::load(&crate::cli::data_dir(), &simplify(&self.root));
            self.breakpoints_dialog = None;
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
        if pressed(Modifiers::COMMAND | Modifiers::SHIFT, Key::F8) {
            self.edit_at_caret(host);
        }
        if pressed(Modifiers::COMMAND | Modifiers::ALT, Key::F5) {
            self.attach_dialog = Some(AttachDialog::open(ctx));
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
            command(
                "view_breakpoints",
                "debugging.view_breakpoints",
                "Ctrl+Shift+F8",
            ),
            command("attach", "debugging.attach_to_process", "Ctrl+Alt+F5"),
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
            "view_breakpoints" | "edit_breakpoint" => self.edit_at_caret(host),
            "attach" => self.attach_dialog = Some(AttachDialog::open(&self.ctx)),
            _ => {}
        }
    }

    fn gutter_commands(&self, path: &Path) -> Vec<Command> {
        let mut all = vec![command(
            "toggle_breakpoint",
            "debugging.toggle_breakpoint",
            "Ctrl+F8",
        )];
        // A right click on a breakpoint puts the caret on its line: this edits it.
        if !self.breakpoints.get(&simplify(path)).is_empty() {
            all.push(command(
                "edit_breakpoint",
                "debugging.edit_breakpoint",
                "Ctrl+Shift+F8",
            ));
        }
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
        (self.breakpoints.get(path).iter())
            .map(|breakpoint| BreakMark {
                line: breakpoint.line,
                state: match session.and_then(|s| s.verified(path, breakpoint.line)) {
                    Some(true) => BreakState::Verified,
                    Some(false) => BreakState::Unverified,
                    None => BreakState::Set,
                },
                kind: kind_of(breakpoint),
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

    fn windows(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        if let Some(mut dialog) = self.breakpoints_dialog.take() {
            let session = self.session.as_ref().filter(|s| *s.state() != State::Ended);
            let supports = session.map(|s| move |capability: &str| s.supports(capability));
            let supports = supports.as_ref().map(|f| f as &dyn Fn(&str) -> bool);
            let (changes, close) = dialog.show(ctx, &self.breakpoints, &self.settings, supports);
            for change in changes {
                self.apply(change, host);
            }
            if !close {
                self.breakpoints_dialog = Some(dialog);
            }
        }
        if let Some(mut dialog) = self.attach_dialog.take() {
            let (chosen, close) = dialog.show(ctx);
            if let Some(what) = chosen {
                self.start(Debuggee::Attach(what), host);
            }
            if !close {
                self.attach_dialog = Some(dialog);
            }
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let again = self.last.is_some();
        let watches = self.settings.watches().to_vec();
        match self.view.show(ui, self.session.as_mut(), &watches, again) {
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
            Some(view::Action::AddWatch(expression)) => self.settings.add_watch(&expression),
            Some(view::Action::EditWatch(index, expression)) => {
                self.settings.edit_watch(index, &expression);
            }
            Some(view::Action::RemoveWatch(index)) => self.settings.remove_watch(index),
            Some(view::Action::SetVariable {
                reference,
                name,
                value,
            }) => {
                if let Some(session) = self.live().filter(|s| *s.state() == State::Stopped) {
                    session.set_variable(reference, &name, &value);
                }
            }
            Some(view::Action::Breakpoints) => {
                self.breakpoints_dialog = Some(BreakpointsDialog::open(&self.breakpoints, None));
            }
            None => {}
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/debugging/mod_tests.rs"]
mod tests;
