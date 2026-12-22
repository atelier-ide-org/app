//! Inline completion: the code the AI assistant suggests after the caret, drawn dimmed in the
//! editor as IntelliJ's full-line completion and Copilot do (ghost text).
//!
//! A pause in the typing ([`DEFAULT_DELAY`]) asks the provider chosen for [`Use::Completion`]
//! for the code between the text before the caret and the text after it, on a thread of its own,
//! one request at a time per editor. The answer is cleaned ([`post`]) and shown while the text
//! before the caret is still the one it was asked for; typing its first characters keeps the
//! rest of it. Tab accepts it, Ctrl+→ its next word, Escape dismisses it, as the keymap says
//! (`ai.inline.*`); any other edit or move of the caret dismisses it.
//!
//! Nothing is sent while inline completion is off ([`toggle`], the status bar), while no
//! provider is set up for completion, nor from the files [`context::excluded`] names. Nothing is
//! counted nor reported anywhere.

pub mod context;
pub mod post;

use super::Use;
use eframe::egui;
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering},
        mpsc::{Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

/// The pause in the typing after which a suggestion is asked for.
pub const DEFAULT_DELAY: Duration = Duration::from_millis(300);

/// Bytes of the line before the caret kept to tell that an answer is still for the text.
const BEFORE_KEPT: usize = 300;

/// The delay of the suggestions. The AI settings do not have one yet: the default.
fn delay() -> Duration {
    DEFAULT_DELAY
}

/// What a suggestion is asked with.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// The text before the caret, from the start of a line.
    pub prefix: String,
    /// The text after the caret, to the end of a line.
    pub suffix: String,
    /// The language of the document, as the editor names it (`rust`, `python`…).
    pub language: String,
    pub path: Option<PathBuf>,
}

/// Where suggestions come from: the AI assistant, a fake one in the tests.
pub trait Source: Send + Sync {
    /// A provider is set up for completion: requests may be sent.
    fn ready(&self) -> bool;
    /// The answer of the model, as it gave it. Blocking: called on a thread of its own.
    fn complete(&self, request: &Request) -> Result<String, String>;
}

/// The provider and model of the AI assistant chosen for completion.
pub struct Assistant;

impl Source for Assistant {
    fn ready(&self) -> bool {
        super::for_use(Use::Completion).is_some()
    }

    fn complete(&self, request: &Request) -> Result<String, String> {
        let (config, model) = super::for_use(Use::Completion)
            .ok_or_else(|| tr!("ai.inline.not_set_up").to_string())?;
        super::provider(&config, super::api_key(&config.id)).complete(
            &model,
            &request.prefix,
            &request.suffix,
            &request.language,
        )
    }
}

// ---- On or off, and what it is doing, for the status bar ------------------------------------

static ENABLED: AtomicBool = AtomicBool::new(true);
/// Requests sent and not answered yet, in every editor.
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
/// How the last request went: one of the `LAST_*`.
static LAST: AtomicU8 = AtomicU8::new(LAST_OK);
const LAST_OK: u8 = 0;
const LAST_ERROR: u8 = 1;
const LAST_UNAVAILABLE: u8 = 2;
static ERROR: Mutex<String> = Mutex::new(String::new());

/// Inline completion is on.
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Turns inline completion on or off (action `ai.inline.toggle`, the status bar).
pub fn toggle() {
    ENABLED.fetch_xor(true, Ordering::Relaxed);
}

/// What the status bar shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Off,
    /// On, waiting for the typing.
    Ready,
    /// A request is on its way.
    Working,
    /// No provider is set up for completion.
    Unavailable,
    /// The last request failed.
    Error,
}

/// The status from its parts.
fn status_of(enabled: bool, in_flight: usize, last: u8) -> Status {
    match (enabled, in_flight, last) {
        (false, ..) => Status::Off,
        (_, 1.., _) => Status::Working,
        (_, _, LAST_ERROR) => Status::Error,
        (_, _, LAST_UNAVAILABLE) => Status::Unavailable,
        _ => Status::Ready,
    }
}

pub fn status() -> Status {
    status_of(
        enabled(),
        IN_FLIGHT.load(Ordering::Relaxed),
        LAST.load(Ordering::Relaxed),
    )
}

fn record(answer: &Result<String, String>) {
    match answer {
        Ok(_) => LAST.store(LAST_OK, Ordering::Relaxed),
        Err(error) => {
            *ERROR.lock().unwrap_or_else(|e| e.into_inner()) = error.clone();
            LAST.store(LAST_ERROR, Ordering::Relaxed);
        }
    }
}

/// The indicator of the status bar: "AI" with a dot for the status; a click turns inline
/// completion on or off.
pub fn status_bar(ui: &mut egui::Ui) {
    let t = crate::ui::theme(ui.ctx());
    let status = status();
    let response = crate::ui::status_text(ui, tr!("ai.inline.status_label"));
    let center = response.rect.right_top() + egui::vec2(-5.0, 7.0);
    let color = match status {
        Status::Off | Status::Unavailable => t.text_disabled,
        Status::Ready => t.success,
        Status::Working => t.accent,
        Status::Error => t.error,
    };
    if status == Status::Off {
        ui.painter()
            .circle_stroke(center, 2.5, egui::Stroke::new(1.0_f32, color));
    } else {
        ui.painter().circle_filled(center, 3.0, color);
    }
    if status == Status::Working {
        ui.ctx().request_repaint_after(Duration::from_millis(250));
    }
    let tip = match status {
        Status::Off => tr!("ai.inline.status_off").to_string(),
        Status::Ready => tr!("ai.inline.status_on").to_string(),
        Status::Working => tr!("ai.inline.status_working").to_string(),
        Status::Unavailable => tr!("ai.inline.status_unavailable").to_string(),
        Status::Error => trf!(
            "ai.inline.status_error",
            error = ERROR.lock().unwrap_or_else(|e| e.into_inner())
        ),
    };
    let toggle_tip = crate::keymap::tip(tr!("ai.inline.status_click"), "ai.inline.toggle");
    if response
        .on_hover_text(format!("{tip}\n{toggle_tip}"))
        .clicked()
    {
        toggle();
    }
}

// ---- The suggestions of an editor -------------------------------------------------------------

/// A request on its way.
struct Flight {
    answer: Receiver<Result<Option<String>, String>>,
    /// The caret when it was sent, and the end of its line before it then.
    at: usize,
    before: String,
}

/// The suggestion shown.
struct Ghost {
    /// Where it starts in the text.
    at: usize,
    /// The end of the line before `at`, as it was when the suggestion was asked for.
    before: String,
    /// All of it: what was typed since is its start.
    text: String,
    /// The revision of the text and the caret it is shown for: past them it goes.
    rev: u64,
    cursor: usize,
}

/// Where the editor is, at a frame.
pub struct View<'a> {
    pub cursor: usize,
    /// Grows with every change of the text.
    pub rev: u64,
    pub language: &'a str,
    pub focused: bool,
    pub read_only: bool,
    pub selection: bool,
    pub carets: usize,
    pub popup: bool,
    /// The caret's line before it, and after it.
    pub line_before: &'a str,
    pub line_after: &'a str,
}

/// The inline completion of one editor.
pub struct InlineState {
    /// The editor offers suggestions: the IDE's editors of files, not the diffs nor the previews.
    allowed: bool,
    path: Option<PathBuf>,
    source: Arc<dyn Source>,
    delay: Duration,
    /// When to ask, after the last edit.
    due: Option<Instant>,
    flight: Option<Flight>,
    ghost: Option<Ghost>,
}

impl Default for InlineState {
    fn default() -> Self {
        Self {
            allowed: false,
            path: None,
            source: Arc::new(Assistant),
            delay: delay(),
            due: None,
            flight: None,
            ghost: None,
        }
    }
}

impl InlineState {
    /// The editor offers suggestions for the file at `path` (none for a document never saved).
    pub fn allow(&mut self, path: Option<&Path>) {
        self.allowed = true;
        if self.path.as_deref() != path {
            self.path = path.map(Path::to_path_buf);
            self.dismiss();
        }
    }

    /// Suggestions come from `source`, asked `delay` after the typing: a fake one in the tests.
    #[cfg(test)]
    pub fn use_source(&mut self, source: Arc<dyn Source>, delay: Duration) {
        self.source = source;
        self.delay = delay;
    }

    /// What is left to insert of the suggestion shown.
    pub fn shown(&self) -> Option<&str> {
        let ghost = self.ghost.as_ref()?;
        ghost.text.get(ghost.cursor - ghost.at..)
    }

    /// What is left of the suggestion when it is still for this caret and this text: the caret
    /// moved by the mouse after the last frame took it out of place.
    pub fn shown_for(&self, cursor: usize, rev: u64) -> Option<&str> {
        self.ghost
            .as_ref()
            .filter(|g| g.cursor == cursor && g.rev == rev)?;
        self.shown()
    }

    pub fn dismiss(&mut self) {
        self.ghost = None;
        self.due = None;
    }

    /// Takes what Accept (all of the rest) or Accept Word inserts. The suggestion stays for
    /// the rest after a word: [`Self::accepted`] tells it where the caret went.
    pub fn take(&mut self, word: bool) -> Option<String> {
        let rest = self.shown()?.to_string();
        if !word {
            self.ghost = None;
            return Some(rest);
        }
        let len = post::word_len(&rest);
        (len > 0).then(|| rest[..len].to_string())
    }

    /// The text inserted by Accept Word is in: the rest of the suggestion goes on after it.
    pub fn accepted(&mut self, cursor: usize, rev: u64) {
        if let Some(ghost) = &mut self.ghost {
            ghost.cursor = cursor;
            ghost.rev = rev;
            if self.shown().is_none_or(str::is_empty) {
                self.ghost = None;
            }
        }
    }

    /// The text was edited: the suggestion stays if what was typed is its start, and a new one
    /// is asked for after the delay.
    pub fn after_edit(&mut self, text: &str, cursor: usize, rev: u64, selection: bool) {
        if !self.allowed {
            return;
        }
        if let Some(ghost) = &mut self.ghost {
            let keep = !selection
                && cursor >= ghost.at
                && text
                    .get(..ghost.at)
                    .is_some_and(|b| b.ends_with(&ghost.before))
                && text
                    .get(ghost.at..cursor)
                    .is_some_and(|typed| post::remaining(&ghost.text, typed).is_some());
            if keep {
                ghost.cursor = cursor;
                ghost.rev = rev;
            } else {
                self.ghost = None;
            }
        }
        self.due = enabled().then(|| Instant::now() + self.delay);
    }

    /// Every frame: the suggestion goes when the caret or the text moved under it, the answer of
    /// a request is taken, a request is sent once the typing paused. Nothing to do, nothing
    /// allocated, for an editor that is not typed in.
    pub fn frame(&mut self, ctx: &egui::Context, text: &str, view: &View) {
        if !self.allowed {
            return;
        }
        let on = enabled();
        let blocked = !on
            || !view.focused
            || view.read_only
            || view.selection
            || view.carets > 1
            || view.popup;
        if let Some(ghost) = &self.ghost
            && (blocked || ghost.rev != view.rev || ghost.cursor != view.cursor)
        {
            self.ghost = None;
        }
        if let Some(flight) = &self.flight {
            match flight.answer.try_recv() {
                Ok(answer) => {
                    let flight = self.flight.take().expect("checked");
                    if let Ok(Some(suggestion)) = answer
                        && !blocked
                    {
                        self.show(flight, suggestion, text, view);
                    }
                }
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => self.flight = None,
            }
        }
        let Some(due) = self.due else {
            return;
        };
        if !on {
            self.due = None;
            return;
        }
        // One request at a time: the next one waits for the answer, which repaints.
        if self.flight.is_some() {
            return;
        }
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        self.due = None;
        let trigger = context::Trigger {
            enabled: on,
            focused: view.focused,
            read_only: view.read_only,
            selection: view.selection,
            carets: view.carets,
            popup: view.popup,
            after: view.line_after,
            path: self.path.as_deref(),
        };
        if self.ghost.is_some() || !context::may_trigger(&trigger) {
            return;
        }
        if !self.source.ready() {
            LAST.store(LAST_UNAVAILABLE, Ordering::Relaxed);
            return;
        }
        self.send(ctx, text, view);
    }

    /// Shows the answer to `flight` when the text before the caret is still the one it was
    /// asked for, less what was typed since over its start.
    fn show(&mut self, flight: Flight, suggestion: String, text: &str, view: &View) {
        let Flight { at, before, .. } = flight;
        let current = view.cursor >= at
            && text.get(..at).is_some_and(|b| b.ends_with(&before))
            && text
                .get(at..view.cursor)
                .is_some_and(|typed| post::remaining(&suggestion, typed).is_some());
        if current {
            self.ghost = Some(Ghost {
                at,
                before,
                text: suggestion,
                rev: view.rev,
                cursor: view.cursor,
            });
        }
    }

    fn send(&mut self, ctx: &egui::Context, text: &str, view: &View) {
        let (prefix, suffix) = context::window(text, view.cursor);
        let request = Request {
            prefix: text[prefix].to_string(),
            suffix: text[suffix].to_string(),
            language: view.language.to_string(),
            path: self.path.clone(),
        };
        let line_before = view.line_before.to_string();
        let keep = line_before.floor_char_boundary(line_before.len().saturating_sub(BEFORE_KEPT));
        let before = line_before[keep..].to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        let source = self.source.clone();
        let ctx = ctx.clone();
        IN_FLIGHT.fetch_add(1, Ordering::Relaxed);
        let spawned = std::thread::Builder::new()
            .name("ai-inline".into())
            .spawn(move || {
                let answer = source.complete(&request);
                record(&answer);
                IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
                let answer = answer.map(|raw| post::clean(&raw, &line_before, &request.suffix));
                let _ = tx.send(answer);
                ctx.request_repaint();
            });
        if spawned.is_err() {
            IN_FLIGHT.fetch_sub(1, Ordering::Relaxed);
            return;
        }
        self.flight = Some(Flight {
            answer: rx,
            at: view.cursor,
            before,
        });
    }
}

#[cfg(test)]
#[path = "../../../../test/features/ai/inline/mod_tests.rs"]
mod tests;
