use super::*;
use crate::app::TERMINAL_TOOL;
use crate::app::tests::ide;
use crate::plugins::builtin::Dock;

/// A tool window of a plugin that opens at the bottom.
fn bottom_tool(ide: &Ide) -> &'static ToolWindow {
    (ide.all_tools().into_iter())
        .find(|tool| tool.id != "terminal" && tool.dock == Dock::Bottom)
        .expect("a plugin with a tool window at the bottom")
}

/// The tool windows open on each side.
fn open(ide: &Ide) -> [Option<&'static str>; 3] {
    [Dock::Left, Dock::Right, Dock::Bottom].map(|dock| ide.dock_content(dock).map(|t| t.id))
}

/// One frame in which Escape is pressed, `before` run first.
fn press_escape(ctx: &egui::Context, ide: &mut Ide, before: impl FnOnce(&mut Ide)) {
    before(ide);
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                vec2(1440.0, 920.0),
            )),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ui| {
            let ctx = &ui.ctx().clone();
            ide.note_escape_owner(ctx);
            ide.leave_mode_on_escape(ctx);
        },
    );
    output.textures_delta.clear();
}

/// An empty frame: egui applies a new zoom at the start of the next one.
fn next_frame(ctx: &egui::Context) {
    let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
    output.textures_delta.clear();
}

#[test]
fn distraction_free_mode_puts_the_tool_windows_back_as_they_were() {
    let ctx = egui::Context::default();
    let mut ide = ide();
    let tool = bottom_tool(&ide);
    ide.show_project = true;
    ide.open_tool(tool);
    let before = open(&ide);
    assert_eq!(before[0], Some("project"));
    assert_eq!(before[2], Some(tool.id));
    assert_eq!(ide.focus, Some(tool.id));

    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::DistractionFree));
    assert!(ide.chrome_hidden() && ide.distraction_free());
    assert_eq!(open(&ide), [None; 3]);
    assert!(
        !ide.appearance.full_screen,
        "not full screen out of Zen mode"
    );
    // A tool window opened in the mode closes when it ends.
    ide.open_tool(&TERMINAL_TOOL);

    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::DistractionFree));
    assert_eq!(ide.appearance.mode, Mode::Normal);
    assert_eq!(open(&ide), before);
    assert!(!ide.show_terminal);
    assert_eq!(ide.focus, Some(tool.id));
}

#[test]
fn zen_mode_is_full_screen_and_gives_back_the_window_it_found() {
    let ctx = egui::Context::default();
    let mut ide = ide();
    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::Zen));
    assert!(ide.appearance.full_screen && ide.distraction_free());
    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::Zen));
    assert!(!ide.appearance.full_screen && !ide.chrome_hidden());

    // Full screen before: still full screen after.
    ide.toggle_appearance(&ctx, Toggle::FullScreen);
    assert!(ide.appearance_on(Toggle::FullScreen));
    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::Zen));
    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::Zen));
    assert!(ide.appearance.full_screen);
    ide.toggle_appearance(&ctx, Toggle::FullScreen);
    assert!(!ide.appearance.full_screen);
}

#[test]
fn presentation_mode_enlarges_the_code_and_gives_its_size_back() {
    let ctx = egui::Context::default();
    let mut ide = ide();
    ide.show_project = true;
    ide.settings.presentation_font_size = 30.0;
    let (font, zoom) = (ide.settings.font_size, ctx.zoom_factor());

    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::Presentation));
    assert!(ide.appearance.full_screen && ide.chrome_hidden() && !ide.distraction_free());
    assert_eq!(open(&ide), [None; 3]);
    next_frame(&ctx);
    assert!((ctx.zoom_factor() - zoom * PRESENTATION_ZOOM).abs() < 1e-4);
    // As large as chosen once zoomed.
    assert!((ide.editor_font_size() * PRESENTATION_ZOOM - 30.0).abs() < 1e-4);
    assert_eq!(ide.settings.font_size, font, "Settings keeps its size");

    // From one mode to another: the first one is left whole.
    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::DistractionFree));
    next_frame(&ctx);
    assert!((ctx.zoom_factor() - zoom).abs() < 1e-4);
    assert_eq!(ide.editor_font_size(), font);
    assert!(!ide.appearance.full_screen);
    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::DistractionFree));
    assert_eq!(open(&ide)[0], Some("project"));

    // No size in Settings: the default one.
    ide.settings.presentation_font_size = 0.0;
    assert_eq!(ide.presentation_font_size(), PRESENTATION_FONT_SIZE);
}

#[test]
fn escape_leaves_a_mode_unless_something_else_takes_it() {
    let ctx = egui::Context::default();
    let mut ide = ide();
    ide.show_project = true;
    ide.toggle_appearance(&ctx, Toggle::Mode(Mode::Zen));

    // The palette closes on Escape: the mode stays.
    press_escape(&ctx, &mut ide, |ide| ide.show_palette = true);
    assert_eq!(ide.appearance.mode, Mode::Zen);
    // The find bar too.
    press_escape(&ctx, &mut ide, |ide| {
        ide.show_palette = false;
        ide.find.open = true;
    });
    assert_eq!(ide.appearance.mode, Mode::Zen);

    press_escape(&ctx, &mut ide, |ide| ide.find.open = false);
    assert_eq!(ide.appearance.mode, Mode::Normal);
    assert!(!ide.appearance.full_screen);
    assert_eq!(open(&ide)[0], Some("project"));
}

#[test]
fn the_actions_are_in_the_keymap_without_a_shortcut() {
    for (_, id, ..) in ACTIONS {
        assert_eq!(crate::keymap::default_keys(id), "", "{id}");
        assert!(crate::keymap::ACTIONS.iter().any(|a| a.id == id), "{id}");
    }
}
