//! A run configuration started in its console with coverage or under a profiler: the files it
//! writes are read once it ends, which the state of its console tells.

use crate::features::services::State;
use crate::plugins::builtin::Host;
use std::{
    path::PathBuf,
    time::{Duration, Instant, SystemTime},
};

/// How often the state of the console is looked at.
const POLL: Duration = Duration::from_millis(1000);
/// A run that has written nothing for this long is no longer waited for.
const GIVE_UP: Duration = Duration::from_secs(4 * 3600);

/// How a watched run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// It wrote one of its files.
    Written,
    /// It ended without writing any.
    Missing,
    GaveUp,
}

pub struct RunWatch {
    /// The name of the configuration, whose state says when it ended.
    pub name: String,
    /// What it writes: files, or a folder it writes files in.
    pub files: Vec<PathBuf>,
    started: SystemTime,
    since: Instant,
    seen_running: bool,
    checked: Option<Instant>,
}

impl RunWatch {
    pub fn new(name: String, files: Vec<PathBuf>) -> Self {
        Self {
            name,
            files,
            // Some file systems keep seconds.
            started: SystemTime::now() - Duration::from_secs(1),
            since: Instant::now(),
            seen_running: false,
            checked: None,
        }
    }

    /// Whether the run ended, looked at once a second.
    pub fn poll(&mut self, ctx: &eframe::egui::Context, host: &dyn Host) -> Option<End> {
        ctx.request_repaint_after(POLL);
        if self.checked.is_some_and(|c| c.elapsed() < POLL) {
            return None;
        }
        self.checked = Some(Instant::now());
        let state = host
            .run_configurations()
            .into_iter()
            .find(|(n, _)| *n == self.name)
            .and_then(|(_, s)| s);
        let running = matches!(state, Some(State::Running | State::Paused));
        self.seen_running |= running;
        let ages: Vec<Duration> = self
            .files
            .iter()
            .filter_map(|f| std::fs::metadata(f).and_then(|m| m.modified()).ok())
            .filter(|m| *m >= self.started)
            .filter_map(|m| m.elapsed().ok())
            .collect();
        let ended = state.is_some() && !running;
        // Without the state of its console (the configuration was renamed): files that no
        // longer change.
        let settled = state.is_none() && ages.iter().any(|a| *a > Duration::from_secs(2));
        if !ages.is_empty() && (ended || settled) {
            Some(End::Written)
        } else if ended && (self.seen_running || self.since.elapsed() > Duration::from_secs(10)) {
            Some(End::Missing)
        } else if self.since.elapsed() > GIVE_UP {
            Some(End::GaveUp)
        } else {
            None
        }
    }
}
