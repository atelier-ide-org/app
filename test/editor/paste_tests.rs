use super::*;
use eframe::egui::{Event, Modifiers, PointerButton, Pos2, Rect, vec2};

/// An editor of `text` drawn in a window, with what the IDE gives it in a real session.
struct Shown {
    ctx: egui::Context,
    state: EditorState,
    text: String,
    language: &'static str,
}

impl Shown {
    fn new(text: &str, language: &'static str) -> Self {
        let ctx = egui::Context::default();
        crate::ui::install(&ctx, crate::theme::builtin()[0].1, 14.0);
        Self {
            ctx,
            state: EditorState::default(),
            text: text.to_string(),
            language,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> Output {
        let mut output = None;
        let theme = crate::theme::builtin()[0].1;
        let marks = [LineMark {
            line: 0,
            kind: MarkKind::Modified,
            before: Some("old".into()),
            revert: None,
        }];
        let options = Options {
            language: self.language,
            highlight: true,
            font: FontId::monospace(14.0),
            theme,
            marks: &marks,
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
            spellcheck: true,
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
                    let id = egui::Id::unique("paste");
                    output = Some(self.state.show(&mut child, id, &mut self.text, &options));
                },
            )
            .drop_without_applying_deltas();
        output.unwrap()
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
}

fn big(lines: usize) -> String {
    (0..lines)
        .map(|n| format!("fn f{n}() {{\n    let x = {n}; // TODO {n}\n}}\n"))
        .collect()
}

fn key(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

/// A file of many lines, scrolled down, all of it replaced by a paste of fewer lines: what was
/// known of the old lines (folds, sticky lines, marks) must not be read past the new end.
#[test]
fn a_paste_over_everything_with_fewer_lines_is_drawn() {
    for (pasted, language) in [
        ("{\"a\":1}".repeat(20_000), "json"),
        ("x".repeat(100_000), "rust"),
        ("fn a() {}\nfn b() {}\n".to_string(), "rust"),
        (String::new(), "rust"),
    ] {
        let mut shown = Shown::new(&big(400), language);
        shown.focus();
        for _ in 0..3 {
            shown.frame(Vec::new());
        }
        // Down in the file, inside a function: sticky lines and folds are about it.
        shown.state.select(big(60).len() + 5, big(60).len() + 5);
        shown.state.scroll_to_cursor = true;
        for _ in 0..3 {
            shown.frame(Vec::new());
        }
        shown.frame(vec![key(Key::A, Modifiers::COMMAND)]);
        shown.frame(vec![Event::Paste(pasted.clone())]);
        for _ in 0..5 {
            shown.frame(Vec::new());
        }
        assert_eq!(shown.text, pasted, "{language}");
    }
}

#[test]
fn a_big_paste_into_a_line_is_drawn() {
    for (text, language) in [
        ("", "rust"),
        ("x", "rust"),
        ("one line", "text"),
        ("{}", "json"),
    ] {
        let mut shown = Shown::new(text, language);
        shown.focus();
        let pasted = big(3000);
        let out = shown.frame(vec![Event::Paste(pasted.clone())]);
        assert!(out.changed, "{language}: the paste is taken");
        for _ in 0..5 {
            shown.frame(Vec::new());
        }
        assert!(shown.text.contains(&pasted));
        // And with Windows line ends, then undone.
        shown.frame(vec![Event::Paste(pasted.replace('\n', "\r\n"))]);
        shown.frame(vec![Event::Key {
            key: Key::Z,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        }]);
        for _ in 0..3 {
            shown.frame(Vec::new());
        }
    }
}

/// The crash of a big paste: a line number of the text before it, past the end of the new one.
#[test]
fn a_line_past_the_end_is_empty_rather_than_a_crash() {
    let mut s = EditorState::default();
    s.sync("one line");
    assert_eq!(s.line_range("one line", 0), 0..8);
    assert_eq!(s.line_range("one line", 42), 8..8);
    assert_eq!(s.line("one line", 3), "");
}
