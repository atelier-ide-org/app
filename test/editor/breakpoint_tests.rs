use super::*;
use eframe::egui::{Event, Modifiers, PointerButton};

/// Where the numbers start and end with three digits of 8 points.
const NUMBERS_X: f32 = 10.0;
const MARKS_X: f32 = 40.0;

#[test]
fn the_numbers_are_for_the_breakpoint_and_the_run_icon_keeps_its_place() {
    let zone = |x, runnable, breakable| number_zone(x, NUMBERS_X, MARKS_X, runnable, breakable);
    // A line that cannot be run: every number is the breakpoint's, up to the change bar.
    for x in [0.0, 10.0, 25.0, 38.5] {
        assert_eq!(zone(x, false, true), Some(NumberZone::Breakpoint), "{x}");
    }
    for x in [-1.0, 39.0, 45.0, 60.0] {
        assert_eq!(zone(x, false, true), None, "{x}");
    }
    // A line that can be run: the icon runs, what is left of it is the breakpoint's.
    assert_eq!(zone(17.0, true, true), Some(NumberZone::Breakpoint));
    assert_eq!(zone(18.0, true, true), Some(NumberZone::Run));
    assert_eq!(zone(38.5, true, true), Some(NumberZone::Run));
    assert_eq!(zone(39.0, true, true), None);
    // No breakpoint in a document without a path, and its run icons still run.
    assert_eq!(zone(10.0, false, false), None);
    assert_eq!(zone(10.0, true, false), None);
    assert_eq!(zone(30.0, true, false), Some(NumberZone::Run));
    // The annotations of the gutter (blame) are not the numbers.
    let annotated = |x| number_zone(x, 150.0, 180.0, false, true);
    assert_eq!(annotated(100.0), None);
    assert_eq!(annotated(145.0), Some(NumberZone::Breakpoint));
    // The dot of a line that can be run is in the breakpoint's part, the other in the number's.
    for runnable in [false, true] {
        let x = breakpoint_x(MARKS_X, runnable);
        assert_eq!(zone(x, runnable, true), Some(NumberZone::Breakpoint));
    }
}

/// An editor of forty lines drawn at the top left of a window, and what it is given.
struct Shown {
    ctx: egui::Context,
    state: EditorState,
    text: String,
    runs: Vec<RunMark>,
    breakable: bool,
    line_numbers: bool,
    modifiers: Modifiers,
}

impl Shown {
    fn new() -> Self {
        let ctx = egui::Context::default();
        crate::ui::install(&ctx, crate::theme::builtin()[0].1, 14.0);
        Self {
            ctx,
            state: EditorState::default(),
            text: (1..=40).map(|n| format!("line {n}\n")).collect(),
            runs: Vec::new(),
            breakable: true,
            line_numbers: true,
            modifiers: Modifiers::NONE,
        }
    }

    fn frame(&mut self, events: Vec<Event>) -> Output {
        let mut output = None;
        let theme = crate::theme::builtin()[0].1;
        let options = Options {
            language: "text",
            highlight: false,
            font: FontId::monospace(14.0),
            theme,
            marks: &[],
            run_marks: &self.runs,
            breakpoints: &[BreakMark {
                line: 3,
                state: BreakState::Verified,
                kind: crate::plugins::builtin::BreakKind::Line,
            }],
            breakable: self.breakable,
            execution_line: Some(5),
            annotations: None,
            gutter_commands: &[],
            assist: None,
            search: &[],
            read_only: true,
            inlay_hints: false,
            sticky_lines: false,
            breadcrumbs: false,
            bookmarks: &[],
            spellcheck: false,
            line_colors: &[],
            coverage: &[],
            line_numbers: self.line_numbers,
        };
        let size = vec2(600.0, 400.0);
        self.ctx
            .run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    events: [vec![Event::ModifiersChanged(self.modifiers)], events].concat(),
                    ..Default::default()
                },
                |ui| {
                    let area = Rect::from_min_size(Pos2::ZERO, size);
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area));
                    let id = egui::Id::unique("breakpoints");
                    output = Some(self.state.show(&mut child, id, &mut self.text, &options));
                },
            )
            .drop_without_applying_deltas();
        output.unwrap()
    }

    fn button(&self, pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: self.modifiers,
        }
    }

    /// A click at `pos`: the lines whose run icon and whose breakpoint it asked for.
    fn click(&mut self, pos: Pos2) -> (Option<usize>, Option<usize>) {
        self.frame(vec![Event::PointerMoved(pos)]);
        let down = self.frame(vec![self.button(pos, true)]);
        assert_eq!(down.breakpoint, None, "the breakpoint waits for the button");
        let up = self.frame(vec![self.button(pos, false)]);
        (down.run.or(up.run), up.breakpoint)
    }
}

#[test]
fn a_click_on_a_number_asks_for_the_breakpoint_of_its_line() {
    let mut shown = Shown::new();
    shown.frame(Vec::new());
    // In the first line, on its number.
    assert_eq!(shown.click(pos2(8.0, 5.0)), (None, Some(0)));
    assert!(shown.state.selection().is_empty(), "no line is selected");
    assert!(shown.state.folded.is_empty());
    // Out of the numbers: the line is selected, as before.
    assert_eq!(shown.click(pos2(47.0, 5.0)), (None, None));
    assert_eq!(shown.state.selection(), 0..7);
    // With Shift the selection of lines goes on to the line clicked.
    shown.modifiers = Modifiers::SHIFT;
    assert_eq!(shown.click(pos2(8.0, 150.0)), (None, None));
    assert!(shown.state.selection().len() > 7);
}

#[test]
fn the_run_icon_of_a_line_still_runs_and_leaves_room_for_the_breakpoint() {
    let mut shown = Shown::new();
    shown.runs = vec![RunMark {
        line: 0,
        label: "test".into(),
        state: RunState::New,
    }];
    shown.frame(Vec::new());
    assert_eq!(shown.click(pos2(30.0, 5.0)), (Some(0), None));
    assert_eq!(shown.click(pos2(8.0, 5.0)), (None, Some(0)));
    assert!(shown.state.selection().is_empty());
}

#[test]
fn a_drag_from_a_number_selects_lines_and_sets_no_breakpoint() {
    let mut shown = Shown::new();
    shown.frame(Vec::new());
    let (from, to) = (pos2(8.0, 5.0), pos2(8.0, 150.0));
    shown.frame(vec![Event::PointerMoved(from)]);
    shown.frame(vec![shown.button(from, true)]);
    shown.frame(vec![Event::PointerMoved(to)]);
    shown.frame(vec![Event::PointerMoved(to)]);
    let up = shown.frame(vec![shown.button(to, false)]);
    assert_eq!(up.breakpoint, None);
    let selection = shown.state.selection();
    assert_eq!(selection.start, 0, "from the line the button went down on");
    assert!(selection.end > 14, "to the line under the pointer");
    // Back on its line before the button is up: still a selection, not a breakpoint.
    shown.frame(vec![Event::PointerMoved(from)]);
    shown.frame(vec![shown.button(from, true)]);
    shown.frame(vec![Event::PointerMoved(to)]);
    shown.frame(vec![Event::PointerMoved(from)]);
    assert_eq!(
        shown.frame(vec![shown.button(from, false)]).breakpoint,
        None
    );
}

#[test]
fn a_document_that_cannot_have_breakpoints_keeps_its_gutter() {
    for (breakable, line_numbers) in [(false, true), (true, false)] {
        let mut shown = Shown::new();
        shown.breakable = breakable;
        shown.line_numbers = line_numbers;
        shown.frame(Vec::new());
        assert_eq!(shown.click(pos2(8.0, 5.0)), (None, None));
        assert_eq!(shown.state.selection(), 0..7, "the line is selected");
    }
}
