use crate::editor::{EditorState, Options};
use crate::features::ai::inline::{Request, Source};
use eframe::egui::{self, Event, FontId, Key, Modifiers, PointerButton, Pos2, Rect, vec2};
use std::{sync::Arc, time::Duration};

/// A provider that answers the same thing every time, or is not set up.
struct Fake(Option<&'static str>);

impl Source for Fake {
    fn ready(&self) -> bool {
        self.0.is_some()
    }

    fn complete(&self, _: &Request) -> Result<String, String> {
        Ok(self.0.unwrap_or_default().to_string())
    }
}

/// An editor of `text` in a window, offering the suggestions of `fake`.
struct Shown {
    ctx: egui::Context,
    state: EditorState,
    text: String,
}

impl Shown {
    fn new(text: &str, fake: Fake) -> Self {
        let ctx = egui::Context::default();
        crate::ui::install(&ctx, crate::theme::builtin()[0].1, 14.0);
        let mut state = EditorState::default();
        state.allow_inline_completion(None);
        state.inline.use_source(Arc::new(fake), Duration::ZERO);
        let mut shown = Self {
            ctx,
            state,
            text: text.to_string(),
        };
        shown.focus();
        shown
    }

    fn frame(&mut self, events: Vec<Event>) {
        let options = Options {
            language: "rust",
            highlight: true,
            font: FontId::monospace(14.0),
            theme: crate::theme::builtin()[0].1,
            marks: &[],
            run_marks: &[],
            breakpoints: &[],
            breakable: true,
            execution_line: None,
            annotations: None,
            gutter_commands: &[],
            assist: None,
            search: &[],
            read_only: false,
            inlay_hints: true,
            sticky_lines: true,
            breadcrumbs: true,
            bookmarks: &[],
            spellcheck: false,
            line_colors: &[],
            coverage: &[],
            line_numbers: true,
        };
        let size = vec2(800.0, 600.0);
        self.ctx
            .run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let area = Rect::from_min_size(Pos2::ZERO, size);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
                    let id = egui::Id::unique("inline");
                    self.state.show(&mut child, id, &mut self.text, &options);
                },
            )
            .drop_without_applying_deltas();
    }

    /// A click in the text, so that the editor has the keyboard.
    fn focus(&mut self) {
        let pos = Pos2::new(200.0, 10.0);
        self.frame(vec![Event::PointerMoved(pos)]);
        for pressed in [true, false] {
            self.frame(vec![Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            }]);
        }
    }

    /// Types `typed` at the end of the line that holds `after`, and waits for the suggestion.
    fn type_after(&mut self, after: &str, typed: &str) -> Option<String> {
        let at = self.text.find(after).unwrap() + after.len();
        self.state.select(at, at);
        self.frame(Vec::new());
        self.frame(vec![Event::Text(typed.into())]);
        for _ in 0..2000 {
            if let Some(shown) = self.state.inline.shown() {
                return Some(shown.to_string());
            }
            self.frame(Vec::new());
            std::thread::sleep(Duration::from_millis(1));
        }
        None
    }

    fn press(&mut self, key: Key, modifiers: Modifiers) {
        self.frame(vec![Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }]);
    }
}

const CODE: &str = "fn main() {\n    let total = \n}\n";

#[test]
fn a_suggestion_appears_and_tab_inserts_it_in_one_undo_step() {
    let mut shown = Shown::new(CODE, Fake(Some("rice * qty;")));
    assert_eq!(
        shown.type_after("total = ", "p").as_deref(),
        Some("rice * qty;")
    );
    shown.press(Key::Tab, Modifiers::NONE);
    assert_eq!(shown.text, "fn main() {\n    let total = price * qty;\n}\n");
    // One step of Undo takes the suggestion away, and only it.
    shown.press(Key::Z, Modifiers::COMMAND);
    assert_eq!(shown.text, "fn main() {\n    let total = p\n}\n");
}

#[test]
fn accept_word_and_escape() {
    let mut shown = Shown::new(CODE, Fake(Some("rice * qty;")));
    shown.type_after("total = ", "p").unwrap();
    shown.press(Key::ArrowRight, Modifiers::COMMAND);
    assert_eq!(shown.text, "fn main() {\n    let total = price\n}\n");
    assert_eq!(shown.state.inline.shown(), Some(" * qty;"));
    // Escape dismisses it, and is not left to the IDE (Zen mode stays): the editor keeps the
    // keyboard.
    shown.frame(Vec::new());
    shown.press(Key::Escape, Modifiers::NONE);
    shown.frame(Vec::new());
    assert!(shown.ctx.memory(|m| m.focused().is_some()));
    assert_eq!(shown.state.inline.shown(), None);
    assert!(!shown.state.take_escape());
    assert_eq!(shown.text, "fn main() {\n    let total = price\n}\n");
}

#[test]
fn tab_indents_as_usual_without_a_suggestion() {
    let mut shown = Shown::new(CODE, Fake(None));
    let at = shown.text.find("total = ").unwrap() + "total = ".len();
    shown.state.select(at, at);
    shown.frame(vec![Event::Text("p".into())]);
    for _ in 0..5 {
        shown.frame(Vec::new());
    }
    assert_eq!(shown.state.inline.shown(), None);
    let at = shown.text.find("\n}").unwrap() + 1;
    shown.state.select(at, at);
    shown.press(Key::Tab, Modifiers::NONE);
    assert_eq!(shown.text, "fn main() {\n    let total = p\n    }\n");
}

#[test]
fn moving_the_caret_dismisses_the_suggestion() {
    let mut shown = Shown::new(CODE, Fake(Some("rice * qty;")));
    shown.type_after("total = ", "p").unwrap();
    shown.press(Key::ArrowLeft, Modifiers::NONE);
    shown.frame(Vec::new());
    assert_eq!(shown.state.inline.shown(), None);
    // Tab is a Tab again.
    shown.press(Key::Tab, Modifiers::NONE);
    assert!(!shown.text.contains("rice"));
}
