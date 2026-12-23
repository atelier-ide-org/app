//! The Run console, as IntelliJ's: a run configuration runs in a terminal tab of its own, in a
//! shell started for that run only, which ends with the program. Its exit code is then the
//! shell's, read from the process itself: the console ends with « Process finished with exit
//! code N », and the tab, the run widget and the list of configurations show how the run went
//! (running, succeeded, failed, stopped).
//!
//! The command is not typed in a shell that keeps running, whose exit code would have to be
//! read back from its output, but given to a shell started for it (`powershell
//! -EncodedCommand`, `sh -ic`), which ends with the program's status: nothing to parse, and
//! nothing a program could print to fool it.

use super::{Ide, Pane, TerminalTab, run_configs::RunConfig};
use crate::{
    project,
    terminal::{Shell, Terminal},
    terminal_layout::Node,
    ui,
};
use eframe::egui;
use std::{
    path::Path,
    time::{Duration, Instant},
};

/// How long the output of a program that ended may still come, before the end of the run is
/// written under it.
const SETTLE: Duration = Duration::from_millis(300);

/// How a run of a configuration goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Running,
    /// Ended with exit code 0.
    Succeeded,
    /// Ended with another exit code, or a signal.
    Failed(i64),
    /// Stopped by the user, or its console closed.
    Stopped,
}

impl RunState {
    /// How a run ended: stopped when the user asked for it, whatever the program answered.
    pub fn finished(stop_asked: bool, code: i64, signal: Option<&str>) -> Self {
        if stop_asked {
            Self::Stopped
        } else if code == 0 && signal.is_none() {
            Self::Succeeded
        } else {
            Self::Failed(code)
        }
    }

    /// The icon of the state, in the vocabulary of the Tests window; none while it runs (a
    /// spinner is drawn).
    pub fn icon(self) -> Option<&'static str> {
        match self {
            Self::Running => None,
            Self::Succeeded => Some("success"),
            Self::Failed(_) => Some("error"),
            Self::Stopped => Some("warning"),
        }
    }

    /// The icon of the state where a spinner cannot be drawn.
    pub fn static_icon(self) -> &'static str {
        self.icon().unwrap_or("run")
    }

    /// The same state, as the Services window shows it.
    pub fn service_state(self) -> crate::features::services::State {
        use crate::features::services::State;
        match self {
            Self::Running => State::Running,
            Self::Succeeded => State::Succeeded,
            Self::Failed(code) => State::Failed(code),
            Self::Stopped => State::Stopped,
        }
    }

    pub fn describe(self) -> String {
        match self {
            Self::Running => tr!("run_state_running").into(),
            Self::Succeeded => tr!("run_state_succeeded").into(),
            Self::Failed(code) => trf!("run_state_failed", code = code),
            Self::Stopped => tr!("run_state_stopped").into(),
        }
    }
}

/// The exit code shown for a status: signed on Windows, where a crash is a negative NTSTATUS
/// (`-1073741510` for Ctrl+C), as IntelliJ shows it.
pub fn exit_code(status: &portable_pty::ExitStatus) -> i64 {
    let code = status.exit_code();
    if cfg!(windows) {
        i64::from(code as i32)
    } else {
        i64::from(code)
    }
}

/// The line written at the end of the console.
pub fn finished_message(code: i64, signal: Option<&str>) -> String {
    match signal {
        Some(signal) => trf!("process_finished_signal", signal = signal),
        None => trf!("process_finished", code = code),
    }
}

/// What is written on the screen at the end of a run: the message on a line of its own, after
/// an empty one, as IntelliJ does.
pub fn finished_text(message: &str, column: u16) -> String {
    let newline = if column > 0 { "\r\n" } else { "" };
    format!("{newline}\r\n\x1b[0m{message}\r\n")
}

/// The PowerShell script that runs `command` and ends with its status: the exit code of the
/// last program when it failed, 1 when a command of PowerShell did, 0 otherwise. PowerShell
/// alone would end with 1 for any failure, losing the code of the program.
pub fn powershell_script(command: &str) -> String {
    format!(
        "$global:LASTEXITCODE = 0\n{command}\nif ($?) {{ exit 0 }}\nif ($LASTEXITCODE) {{ exit $LASTEXITCODE }}\nexit 1\n"
    )
}

/// A script for `-EncodedCommand`: UTF-16 in base 64, so no quote of the command can be taken
/// apart on the command line of Windows.
pub fn encode_powershell(script: &str) -> String {
    use base64::Engine;
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

/// `shell`, started to run `command` and end with its exit code.
pub fn run_shell(shell: &Shell, command: &str) -> Shell {
    // A Windows path names the shell on every system, so split on both separators.
    let name = shell.program.rsplit(['/', '\\']).next().unwrap_or_default();
    let program = Path::new(name)
        .file_stem()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let args = match program.as_str() {
        "powershell" | "pwsh" => vec![
            "-NoLogo".into(),
            "-EncodedCommand".into(),
            encode_powershell(&powershell_script(command)),
        ],
        // The shell of the user in the distribution, interactive as in its terminal, so that what
        // its start files set (PATH, nvm…) is there; `-e` gives it the command untouched.
        "wsl" => {
            let mut args = shell.args.clone();
            args.extend(
                [
                    "-e",
                    "sh",
                    "-c",
                    "exec \"${SHELL:-/bin/sh}\" -ic \"$0\"",
                    command,
                ]
                .map(String::from),
            );
            args
        }
        _ => vec!["-ic".into(), command.into()],
    };
    Shell {
        name: shell.name.clone(),
        program: shell.program.clone(),
        args,
    }
}

/// Ends a process and those it started: the shell of a run is not alone when its program
/// started others (cargo run, npm…).
fn kill_tree(pid: u32) {
    let mut command = if cfg!(windows) {
        let mut c = std::process::Command::new("taskkill");
        c.args(["/PID", &pid.to_string(), "/T", "/F"]);
        c
    } else {
        // The shell of a terminal leads a session of its own: its group is its pid.
        let mut c = std::process::Command::new("kill");
        c.args(["-KILL", "--", &format!("-{pid}")]);
        c
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let _ = command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status();
}

/// The run of a configuration, in its console.
pub(super) struct RunSession {
    /// The pane of its console.
    pub pane: u64,
    /// The process of the shell that runs it: another one in the pane means it was restarted.
    pid: Option<u32>,
    pub state: RunState,
    /// The configuration as it ran, to run it again.
    config: RunConfig,
    /// The user asked to stop it: Ctrl+C was sent, a second Stop kills it.
    stop_asked: bool,
    /// When its end was seen, to let the last output come first.
    ended: Option<Instant>,
}

/// Draws the state of a run: a spinner while it runs, else its icon.
pub(super) fn paint_state(ui: &egui::Ui, center: egui::Pos2, state: RunState) {
    let rect = egui::Rect::from_center_size(center, egui::vec2(14.0, 14.0));
    match state.icon() {
        Some(icon) => ui::paint_icon(ui, icon, rect),
        None => egui::Spinner::new().paint_at(ui, rect),
    }
}

fn panes_mut(tab: &mut TerminalTab) -> Vec<&mut Pane> {
    tab.root.leaves_mut()
}

impl Ide {
    /// The pane `id`, in the Terminal panel or in a terminal window.
    fn pane_mut(&mut self, id: u64) -> Option<&mut Pane> {
        self.terminals
            .iter_mut()
            .chain(self.terminal_windows.iter_mut().map(|w| &mut w.tab))
            .flat_map(panes_mut)
            .find(|p| p.id == id)
    }

    /// The shell runs start in: the one of the terminal, inside the distribution of a WSL
    /// project.
    fn run_base_shell(&self) -> Shell {
        crate::wsl::parse(&self.root).map_or_else(Shell::default_shell, |w| Shell::wsl(&w.distro))
    }

    /// Runs a configuration in its console: the tab of its last run, else a new one. A run
    /// still going is ended first, as IntelliJ's Rerun does.
    pub(super) fn run_config(&mut self, config: &RunConfig) {
        self.set_terminal(true);
        let base = self.run_base_shell();
        let shell = run_shell(&base, &config.command);
        let folder = config.folder(&self.root);
        let previous = self.run_panes.get(&config.name).map(|s| s.pane);
        if let Some(id) = previous
            && let Some(pane) = self.pane_mut(id)
            && !pane.term.exited
            && let Some(pid) = pane.term.pid()
        {
            kill_tree(pid);
        }
        let env = if self.settings.disabled_builtins.contains("runtimes") {
            Vec::new()
        } else {
            crate::plugins::builtins::runtimes::environment(&project::simplify(&self.root))
        };
        let mut term = match Terminal::start(&folder, &shell, &env) {
            Ok(term) => term,
            Err(e) => {
                self.terminal_error =
                    trf!("cannot_start", name = shell.name, e = format!("{:#}", e));
                return;
            }
        };
        self.terminal_error.clear();
        term.run = true;
        // Splitting the console opens the shell of the terminal, not the run again.
        term.shell = base;
        let pid = term.pid();
        let id = match previous.filter(|id| self.pane_mut(*id).is_some()) {
            Some(id) => {
                if let Some(slot) = self.pane_mut(id) {
                    slot.term = term;
                    slot.selection = Default::default();
                }
                if let Some(index) = self
                    .terminals
                    .iter()
                    .position(|tab| tab.root.leaves().iter().any(|p| p.id == id))
                {
                    self.active_terminal = index;
                    self.terminals[index].active = id;
                }
                id
            }
            None => {
                self.next_pane += 1;
                let id = self.next_pane;
                self.terminals.push(TerminalTab {
                    active: id,
                    root: Node::Leaf(Pane {
                        id,
                        term,
                        selection: Default::default(),
                    }),
                    title: Some(config.name.clone()),
                });
                self.active_terminal = self.terminals.len() - 1;
                id
            }
        };
        self.run_panes.insert(
            config.name.clone(),
            RunSession {
                pane: id,
                pid,
                state: RunState::Running,
                config: config.clone(),
                stop_asked: false,
                ended: None,
            },
        );
    }

    /// The pane of the selected configuration, while its run goes on.
    pub(super) fn run_pane(&self) -> Option<u64> {
        let name = self.run_configs.1.selected.as_ref()?;
        let session = self.run_panes.get(name)?;
        (session.state == RunState::Running).then_some(session.pane)
    }

    /// Shows the console of the last run of `name` in the Terminal panel (the Services window).
    pub(super) fn show_run_console(&mut self, name: &str) {
        let Some(id) = self.run_panes.get(name).map(|s| s.pane) else {
            return;
        };
        if let Some(index) = self
            .terminals
            .iter()
            .position(|tab| tab.root.leaves().iter().any(|p| p.id == id))
        {
            self.set_terminal(true);
            self.active_terminal = index;
            self.terminals[index].active = id;
        }
    }

    /// The state of the last run of configuration `name`.
    pub(super) fn run_state(&self, name: &str) -> Option<RunState> {
        self.run_panes.get(name).map(|s| s.state)
    }

    /// The configuration whose console is in `tab`, and how its run goes.
    pub(super) fn run_of_tab(&self, tab: &TerminalTab) -> Option<(String, RunState)> {
        let leaves = tab.root.leaves();
        self.run_panes
            .iter()
            .find(|(_, s)| leaves.iter().any(|p| p.id == s.pane))
            .map(|(name, s)| (name.clone(), s.state))
    }

    /// The configuration whose console is the active pane of the Terminal panel.
    fn active_run(&self) -> Option<String> {
        let tab = self.terminals.get(self.active_terminal)?;
        self.run_panes
            .iter()
            .find(|(_, s)| s.pane == tab.active)
            .map(|(name, _)| name.clone())
    }

    /// Runs configuration `name` again, as it is now, else as it last ran.
    pub(super) fn rerun(&mut self, name: &str) {
        let config = self
            .run_configs()
            .get(name)
            .cloned()
            .or_else(|| self.run_panes.get(name).map(|s| s.config.clone()));
        if let Some(config) = config {
            self.run_config(&config);
        }
    }

    /// Restarting the active pane of the panel: a console runs its configuration again. False
    /// when the pane is a plain shell.
    pub(super) fn rerun_active(&mut self) -> bool {
        match self.active_run() {
            Some(name) => {
                self.rerun(&name);
                true
            }
            None => false,
        }
    }

    /// Stops the run of `name`: Ctrl+C first, as IntelliJ asks the program to end, then the
    /// whole process tree when asked again.
    pub(super) fn stop_config(&mut self, name: &str) -> bool {
        let Some(session) = self.run_panes.get(name) else {
            return false;
        };
        if session.state != RunState::Running {
            return false;
        }
        let (id, again) = (session.pane, session.stop_asked);
        let result = match self.pane_mut(id) {
            Some(pane) if again => {
                if let Some(pid) = pane.term.pid() {
                    kill_tree(pid);
                }
                Ok(())
            }
            Some(pane) => pane.term.write(b"\x03"),
            None => Ok(()),
        };
        if let Some(session) = self.run_panes.get_mut(name) {
            session.stop_asked = true;
        }
        self.report(result);
        true
    }

    /// Ctrl+F2 on a run: the one of the active console, else the one of the selected
    /// configuration. False when neither runs.
    pub(super) fn stop_config_run(&mut self) -> bool {
        if let Some(name) = self.active_run()
            && self.stop_config(&name)
        {
            return true;
        }
        match self.run_configs.1.selected.clone() {
            Some(name) => self.stop_config(&name),
            None => false,
        }
    }

    /// The configurations still running in `shells`, by name, when nothing they started runs:
    /// a program PowerShell runs itself is not a process of its own, yet closing its console
    /// stops it.
    pub(super) fn runs_in(&self, shells: &[u32]) -> Vec<String> {
        self.run_panes
            .iter()
            .filter(|(_, s)| s.state == RunState::Running)
            .filter(|(_, s)| s.pid.is_some_and(|pid| shells.contains(&pid)))
            .filter(|(_, s)| {
                s.pid
                    .is_some_and(|pid| crate::stats::running_under(&[pid]).is_empty())
            })
            .map(|(name, _)| name.clone())
            .collect()
    }

    /// Each frame: the shortcuts of a focused console, and the end of the runs.
    pub(super) fn watch_runs(&mut self, ctx: &egui::Context) {
        let focused = self
            .terminals
            .get(self.active_terminal)
            .filter(|_| self.show_terminal)
            .is_some_and(|tab| tab.root.leaves().iter().any(|p| p.term.focused));
        if focused && let Some(name) = self.active_run() {
            let pressed = |id| crate::keymap::pressed(ctx, id);
            if pressed("run.rerun") {
                self.rerun(&name);
            } else if pressed("run.stop") {
                self.stop_config(&name);
            } else if pressed("run.run") {
                self.run_selected();
            }
        }
        let running: Vec<String> = self
            .run_panes
            .iter()
            .filter(|(_, s)| s.state == RunState::Running)
            .map(|(name, _)| name.clone())
            .collect();
        for name in running {
            let Some(session) = self.run_panes.get(&name) else {
                continue;
            };
            let (id, pid, stop_asked, ended) =
                (session.pane, session.pid, session.stop_asked, session.ended);
            let mut state = None;
            let mut seen = ended;
            match self.pane_mut(id) {
                // Its console was closed, or restarted with a shell.
                None => state = Some(RunState::Stopped),
                Some(pane) if pane.term.pid() != pid => state = Some(RunState::Stopped),
                Some(pane) if pane.term.exited => match ended {
                    None => {
                        seen = Some(Instant::now());
                        ctx.request_repaint_after(SETTLE);
                    }
                    Some(at) if at.elapsed() < SETTLE => ctx.request_repaint_after(SETTLE),
                    Some(_) => {
                        let (code, signal) = pane.term.exit_status().map_or((-1, None), |s| {
                            (exit_code(s), s.signal().map(str::to_string))
                        });
                        let column = pane.term.screen_ref().cursor_position().1;
                        let message = finished_message(code, signal.as_deref());
                        pane.term.print(&finished_text(&message, column));
                        state = Some(RunState::finished(stop_asked, code, signal.as_deref()));
                        ctx.request_repaint();
                    }
                },
                Some(_) => {}
            }
            if let Some(session) = self.run_panes.get_mut(&name) {
                session.ended = seen;
                if let Some(state) = state {
                    session.state = state;
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../../test/app/run_console/tests.rs"]
mod tests;
