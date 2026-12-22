use super::*;
use std::sync::atomic::AtomicUsize;

/// A provider that answers `answer` after `wait`, and counts the requests.
struct Fake {
    ready: bool,
    answer: String,
    wait: Duration,
    calls: AtomicUsize,
}

impl Fake {
    fn new(answer: &str) -> Arc<Self> {
        Arc::new(Self {
            ready: true,
            answer: answer.to_string(),
            wait: Duration::ZERO,
            calls: AtomicUsize::new(0),
        })
    }
}

impl Source for Fake {
    fn ready(&self) -> bool {
        self.ready
    }

    fn complete(&self, _: &Request) -> Result<String, String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        std::thread::sleep(self.wait);
        Ok(self.answer.clone())
    }
}

fn view<'a>(text: &'a str, cursor: usize, rev: u64) -> View<'a> {
    let start = text[..cursor].rfind('\n').map_or(0, |i| i + 1);
    let end = text[cursor..].find('\n').map_or(text.len(), |i| cursor + i);
    View {
        cursor,
        rev,
        language: "rust",
        focused: true,
        read_only: false,
        selection: false,
        carets: 1,
        popup: false,
        line_before: &text[start..cursor],
        line_after: &text[cursor..end],
    }
}

fn state(source: Arc<dyn Source>, path: Option<&Path>) -> InlineState {
    let mut state = InlineState::default();
    state.allow(path);
    state.use_source(source, Duration::ZERO);
    state
}

/// Frames until the request in flight is answered.
fn settle(state: &mut InlineState, ctx: &egui::Context, text: &str, view: &View) {
    for _ in 0..2000 {
        state.frame(ctx, text, view);
        if state.flight.is_none() {
            return;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("no answer");
}

#[test]
fn the_status_bar_says_what_inline_completion_does() {
    assert_eq!(status_of(false, 3, LAST_ERROR), Status::Off);
    assert_eq!(status_of(true, 1, LAST_OK), Status::Working);
    assert_eq!(status_of(true, 0, LAST_ERROR), Status::Error);
    assert_eq!(status_of(true, 0, LAST_UNAVAILABLE), Status::Unavailable);
    assert_eq!(status_of(true, 0, LAST_OK), Status::Ready);
}

#[test]
fn a_suggestion_is_shown_and_typing_its_start_keeps_the_rest() {
    let ctx = egui::Context::default();
    let fake = Fake::new("bar()");
    let mut state = state(fake.clone(), None);
    let text = "foo.";
    state.after_edit(text, 4, 1, false);
    settle(&mut state, &ctx, text, &view(text, 4, 1));
    assert_eq!(state.shown(), Some("bar()"));
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
    // Typed as suggested: the rest stays, and nothing is asked again.
    let text = "foo.ba";
    state.after_edit(text, 6, 2, false);
    state.frame(&ctx, text, &view(text, 6, 2));
    assert_eq!(state.shown(), Some("r()"));
    assert_eq!(state.shown_for(6, 2), Some("r()"));
    assert_eq!(state.shown_for(5, 2), None);
    assert!(state.flight.is_none());
    // Typed otherwise: it goes.
    let text = "foo.bx";
    state.after_edit(text, 6, 3, false);
    assert_eq!(state.shown(), None);
}

#[test]
fn the_caret_moved_or_a_selection_dismisses_the_suggestion() {
    let ctx = egui::Context::default();
    let mut state = state(Fake::new("bar()"), None);
    let text = "foo.";
    state.after_edit(text, 4, 1, false);
    settle(&mut state, &ctx, text, &view(text, 4, 1));
    assert!(state.shown().is_some());
    state.frame(&ctx, text, &view(text, 3, 1));
    assert_eq!(state.shown(), None);
    state.after_edit(text, 4, 1, false);
    settle(&mut state, &ctx, text, &view(text, 4, 1));
    assert!(state.shown().is_some());
    let selected = View {
        selection: true,
        ..view(text, 4, 1)
    };
    state.frame(&ctx, text, &selected);
    assert_eq!(state.shown(), None);
}

#[test]
fn an_answer_for_another_text_is_dropped() {
    let ctx = egui::Context::default();
    let mut state = state(Fake::new("bar()"), None);
    state.after_edit("foo.", 4, 1, false);
    state.frame(&ctx, "foo.", &view("foo.", 4, 1));
    assert!(state.flight.is_some());
    // The line before the caret changed before the answer came.
    let text = "fox.";
    settle(&mut state, &ctx, text, &view(text, 4, 2));
    assert_eq!(state.shown(), None);
}

#[test]
fn one_request_at_a_time() {
    let ctx = egui::Context::default();
    let fake = Arc::new(Fake {
        wait: Duration::from_millis(150),
        ..Arc::into_inner(Fake::new("bar()")).unwrap()
    });
    let mut state = state(fake.clone(), None);
    state.after_edit("foo.", 4, 1, false);
    state.frame(&ctx, "foo.", &view("foo.", 4, 1));
    while fake.calls.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(1));
    }
    // Typed while it runs: the next request waits for the answer.
    let text = "foo.x";
    state.after_edit(text, 5, 2, false);
    state.frame(&ctx, text, &view(text, 5, 2));
    assert_eq!(fake.calls.load(Ordering::SeqCst), 1);
    assert!(state.due.is_some());
    // The answer does not fit what was typed: dropped, and the next request goes once it
    // came; its answer is shown.
    settle(&mut state, &ctx, text, &view(text, 5, 2));
    assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
    assert_eq!(state.shown(), Some("bar()"));
}

#[test]
fn nothing_is_sent_from_a_secret_file_nor_without_a_provider() {
    let ctx = egui::Context::default();
    let fake = Fake::new("SECRET=1");
    let mut state = state(fake.clone(), Some(Path::new("project/.env")));
    state.after_edit("A=", 2, 1, false);
    state.frame(&ctx, "A=", &view("A=", 2, 1));
    assert!(state.flight.is_none());
    let unset = Arc::new(Fake {
        ready: false,
        ..Arc::into_inner(Fake::new("x")).unwrap()
    });
    let mut state = self::state(unset.clone(), None);
    state.after_edit("A=", 2, 1, false);
    state.frame(&ctx, "A=", &view("A=", 2, 1));
    assert!(state.flight.is_none());
    // An editor that does not offer suggestions asks nothing either.
    let mut idle = InlineState::default();
    idle.use_source(fake.clone(), Duration::ZERO);
    idle.after_edit("A=", 2, 1, false);
    idle.frame(&ctx, "A=", &view("A=", 2, 1));
    assert!(idle.flight.is_none() && idle.due.is_none());
    assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
    assert_eq!(unset.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn accept_word_leaves_the_rest() {
    let ctx = egui::Context::default();
    let mut state = state(Fake::new("rice * qty;"), None);
    let text = "let total = p";
    state.after_edit(text, 13, 1, false);
    settle(&mut state, &ctx, text, &view(text, 13, 1));
    assert_eq!(state.take(true).as_deref(), Some("rice"));
    state.accepted(17, 2);
    assert_eq!(state.shown(), Some(" * qty;"));
    assert_eq!(state.take(false).as_deref(), Some(" * qty;"));
    assert_eq!(state.shown(), None);
}
