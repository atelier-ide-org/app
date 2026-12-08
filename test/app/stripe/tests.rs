use super::*;
use crate::app::tests::ide;

fn ids(ide: &Ide, slot: Slot) -> Vec<&'static str> {
    ide.slot_tools(slot).iter().map(|tool| tool.id).collect()
}

/// A tool window of a plugin that opens at the bottom until it is moved.
fn bottom_tool(ide: &Ide) -> &'static ToolWindow {
    (ide.all_tools().into_iter())
        .find(|tool| tool.id != "terminal" && tool.dock == Dock::Bottom)
        .expect("a plugin with a tool window at the bottom")
}

#[test]
fn a_tool_window_opens_where_its_button_was_moved() {
    let mut ide = ide();
    let tool = bottom_tool(&ide);
    assert!(ids(&ide, Slot::LeftBottom).contains(&tool.id));
    ide.open_tool(tool);
    assert_eq!(ide.bottom_tool.map(|t| t.id), Some(tool.id));
    // Moved while open: it is open on its new side, and no longer at the bottom.
    ide.place(tool, Slot::RightTop, 0);
    assert_eq!(ids(&ide, Slot::RightTop)[0], tool.id);
    assert!(!ids(&ide, Slot::LeftBottom).contains(&tool.id));
    assert_eq!(ide.right_tool.map(|t| t.id), Some(tool.id));
    assert_eq!(ide.bottom_tool.map(|t| t.id), None);
    assert!(ide.tool_visible(tool));
    ide.toggle_tool(tool);
    assert_eq!(ide.right_tool.map(|t| t.id), None);
    // At the bottom of the right stripe, it opens at the bottom again.
    ide.place(tool, Slot::RightBottom, 0);
    ide.open_tool(tool);
    assert_eq!(ide.bottom_tool.map(|t| t.id), Some(tool.id));
}

#[test]
fn buttons_are_ordered_hidden_and_put_back() {
    let mut ide = ide();
    let before = ids(&ide, Slot::LeftBottom);
    assert!(before.len() >= 2, "{before:?}");
    let last = *before.last().unwrap();
    let tool = ide.all_tools().into_iter().find(|t| t.id == last).unwrap();
    ide.place(tool, Slot::LeftBottom, 0);
    let mut moved = before.clone();
    moved.rotate_right(1);
    assert_eq!(ids(&ide, Slot::LeftBottom), moved);
    ide.set_hidden(tool, true);
    assert!(!ids(&ide, Slot::LeftBottom).contains(&last));
    // Hidden, not closed for good: its shortcut and the menus still open it.
    ide.open_tool(tool);
    assert!(ide.tool_visible(tool));
    ide.rearrange(|ide| ide.settings.stripes.clear());
    assert_eq!(ids(&ide, Slot::LeftBottom), before);
    assert!(ide.tool_visible(tool));
}

#[test]
fn the_windows_of_the_ide_move_too_one_window_a_side() {
    let mut ide = ide();
    let tool = |ide: &Ide, id: &str| ide.all_tools().into_iter().find(|t| t.id == id).unwrap();
    let (project, terminal, notes) = (
        tool(&ide, "project"),
        tool(&ide, "terminal"),
        tool(&ide, "notifications"),
    );
    assert!(ide.tool_visible(project), "open on the left at first");
    // The project on the right: open there, and nothing on the left.
    ide.place(project, Slot::RightTop, 0);
    assert!(ide.tool_visible(project));
    assert_eq!(ide.dock_content(Dock::Right).map(|t| t.id), Some("project"));
    assert_eq!(ide.dock_content(Dock::Left).map(|t| t.id), None);
    // The notifications open on the same side: they take it, and give it back.
    ide.open_tool(notes);
    assert!(ide.tool_visible(notes) && !ide.tool_visible(project));
    ide.toggle_tool(notes);
    assert_eq!(ide.dock_content(Dock::Right).map(|t| t.id), None);
    ide.toggle_tool(project);
    assert!(ide.tool_visible(project));
    // The terminal on the left; the window of a plugin opened there closes it.
    ide.place(terminal, Slot::LeftTop, 0);
    ide.set_terminal(true);
    assert_eq!(ide.dock_content(Dock::Left).map(|t| t.id), Some("terminal"));
    assert_eq!(ide.dock_content(Dock::Bottom).map(|t| t.id), None);
    let plugin = bottom_tool(&ide);
    ide.place(plugin, Slot::LeftTop, 0);
    ide.open_tool(plugin);
    assert_eq!(ide.dock_content(Dock::Left).map(|t| t.id), Some(plugin.id));
    ide.toggle_tool(plugin);
    assert_eq!(ide.dock_content(Dock::Left).map(|t| t.id), None);
    // The project comes back when the window of a plugin that took its side closes.
    ide.place(plugin, Slot::RightTop, 0);
    ide.open_tool(plugin);
    assert!(!ide.tool_visible(project));
    ide.toggle_tool(plugin);
    assert!(ide.tool_visible(project));
}
