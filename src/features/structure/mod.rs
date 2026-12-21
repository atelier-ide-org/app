//! The Structure tool window (Alt+7): the outline of the active document as a tree, as
//! IntelliJ shows it on the left. It follows the active document and its caret, and a click
//! goes to a symbol. The symbols are those of File Structure (Ctrl+F12): the language server,
//! or the IDE's own reading of the language.

use crate::{
    languages::{Oneshot, Symbol, fuzzy_match},
    plugins::builtin::{BuiltinPlugin, Dock, Host, ToolWindow},
    ui,
};
use eframe::egui::{self, Align2, FontId, RichText, pos2, vec2};
use std::{
    collections::HashSet,
    time::{Duration, Instant},
};

pub static TOOL_WINDOWS: [ToolWindow; 1] = [ToolWindow {
    id: "structure.view",
    title: crate::i18n::Text("structure.structure"),
    icon: "structure",
    dock: Dock::Left,
    shortcut: "Alt+7",
}];

const ROW_HEIGHT: f32 = 24.0;
/// While the document is edited, its structure is asked again at most this often.
const DELAY: Duration = Duration::from_millis(400);
const INDENT: f32 = 16.0;

/// The symbol that holds `index`: the closest one before it that is less deep.
pub fn parent(symbols: &[Symbol], index: usize) -> Option<usize> {
    let depth = symbols.get(index)?.depth;
    (0..index).rev().find(|&i| symbols[i].depth < depth)
}

/// Whether the symbols that follow `index` are inside it.
pub fn has_children(symbols: &[Symbol], index: usize) -> bool {
    match (symbols.get(index), symbols.get(index + 1)) {
        (Some(s), Some(next)) => next.depth > s.depth,
        _ => false,
    }
}

/// What names a symbol across the readings of its document, to keep it collapsed: the names of
/// the symbols that hold it, then its own.
pub fn key(symbols: &[Symbol], index: usize) -> String {
    let mut names = vec![symbols[index].name.as_str()];
    let mut at = index;
    while let Some(up) = parent(symbols, at) {
        names.push(&symbols[up].name);
        at = up;
    }
    names.reverse();
    names.join("/")
}

/// The symbol the caret is in, as File Structure preselects it: the last one that starts
/// before it.
pub fn current(symbols: &[Symbol], cursor: usize) -> Option<usize> {
    symbols.iter().rposition(|s| s.range.start <= cursor)
}

/// The symbols shown, by index. Filtered, those whose name matches, with the ones that hold
/// them, whatever is collapsed; else the tree, without what is inside a collapsed symbol.
pub fn rows(symbols: &[Symbol], collapsed: &HashSet<String>, filter: &str) -> Vec<usize> {
    let filter = filter.trim();
    if !filter.is_empty() {
        let mut shown = vec![false; symbols.len()];
        for (i, symbol) in symbols.iter().enumerate() {
            if fuzzy_match(filter, &symbol.name).is_some() {
                shown[i] = true;
                let mut at = i;
                while let Some(up) = parent(symbols, at) {
                    shown[up] = true;
                    at = up;
                }
            }
        }
        return (0..symbols.len()).filter(|&i| shown[i]).collect();
    }
    let mut out = Vec::new();
    let mut hidden_below: Option<usize> = None;
    for (i, symbol) in symbols.iter().enumerate() {
        if let Some(depth) = hidden_below {
            if symbol.depth > depth {
                continue;
            }
            hidden_below = None;
        }
        out.push(i);
        if has_children(symbols, i) && collapsed.contains(&key(symbols, i)) {
            hidden_below = Some(symbol.depth);
        }
    }
    out
}

#[derive(Default)]
pub struct StructurePlugin {
    /// The document (its key) and the revision the symbols are of.
    shown: Option<(u64, u64)>,
    symbols: Vec<Symbol>,
    asking: Option<(Oneshot<Vec<Symbol>>, u64, u64)>,
    asked_at: Option<Instant>,
    filter: String,
    collapsed: HashSet<String>,
}

impl StructurePlugin {
    /// Takes the answer, and asks again when the document changed.
    fn follow(&mut self, ctx: &egui::Context, host: &dyn Host, key: u64, revision: u64) {
        if self.shown.is_some_and(|(k, _)| k != key) {
            self.shown = None;
            self.symbols.clear();
            self.collapsed.clear();
        }
        if let Some((answer, k, r)) = &self.asking {
            if *k != key {
                self.asking = None;
            } else if let Some(symbols) = answer.take() {
                self.shown = Some((*k, *r));
                self.symbols = symbols;
                self.asking = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(60));
                return;
            }
        }
        if self.shown == Some((key, revision)) {
            return;
        }
        // Another document is read at once; an edited one once the typing slows down.
        let waited = self.asked_at.is_none_or(|at| at.elapsed() >= DELAY);
        if self.shown.is_some() && !waited {
            ctx.request_repaint_after(DELAY);
            return;
        }
        self.asked_at = Some(Instant::now());
        match host.outline_symbols() {
            Some(answer) => {
                self.asking = Some((answer, key, revision));
                ctx.request_repaint_after(Duration::from_millis(60));
            }
            None => {
                self.shown = Some((key, revision));
                self.symbols.clear();
            }
        }
    }

    fn toggle(&mut self, index: usize) {
        let key = key(&self.symbols, index);
        if !self.collapsed.remove(&key) {
            self.collapsed.insert(key);
        }
    }
}

/// Draws the letter of the kind of a symbol in its colored square, as the completion and File
/// Structure lists show it.
fn paint_kind(ui: &egui::Ui, center: egui::Pos2, kind: crate::languages::ItemKind) {
    let t = ui::theme(ui.ctx());
    let (letter, color) = crate::editor::kind_style(kind);
    let badge = egui::Rect::from_center_size(center, vec2(15.0, 15.0));
    let painter = ui.painter();
    painter.rect_filled(badge, t.components.badge.radius, color.gamma_multiply(0.22));
    painter.text(
        badge.center(),
        Align2::CENTER_CENTER,
        letter,
        FontId::monospace(11.0),
        color,
    );
}

impl BuiltinPlugin for StructurePlugin {
    fn core(&self) -> bool {
        true
    }
    fn id(&self) -> &'static str {
        "structure"
    }
    fn name(&self) -> &'static str {
        tr!("structure.structure")
    }
    fn description(&self) -> &'static str {
        tr!("structure.outline_active_file")
    }
    fn icon(&self) -> &'static str {
        "structure"
    }
    fn tool_windows(&self) -> &'static [ToolWindow] {
        &TOOL_WINDOWS
    }

    fn shortcuts(&mut self, ctx: &egui::Context, host: &mut dyn Host) {
        use egui::{Key, Modifiers};
        if ctx.input_mut(|i| i.consume_key(Modifiers::ALT, Key::Num7)) {
            host.show_tool_window(&TOOL_WINDOWS[0]);
        }
    }

    fn tool_window(&mut self, _id: &str, ui: &mut egui::Ui, host: &mut dyn Host) {
        let t = ui::theme(ui.ctx());
        let Some(outline) = host.outline() else {
            self.shown = None;
            self.asking = None;
            self.symbols.clear();
            ui.add_space(12.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(tr!("structure.no_file")).color(t.text_secondary))
            });
            return;
        };
        self.follow(ui.ctx(), host, outline.key, outline.revision);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let width = (ui.available_width() - 2.0 * (ui::BUTTON + 4.0)).max(80.0);
            ui::search_field(ui, &mut self.filter, tr!("structure.filter"), width);
            if ui::icon_button(ui, "expandAll", tr!("structure.expand_all")).clicked() {
                self.collapsed.clear();
            }
            if ui::icon_button(ui, "collapseAll", tr!("structure.collapse_all")).clicked() {
                self.collapsed = (0..self.symbols.len())
                    .filter(|&i| has_children(&self.symbols, i))
                    .map(|i| key(&self.symbols, i))
                    .collect();
            }
        });
        ui.add_space(4.0);
        if self.symbols.is_empty() {
            let text = if self.asking.is_some() {
                tr!("structure.reading")
            } else {
                tr!("structure.no_structure")
            };
            ui.add_space(8.0);
            ui.vertical_centered(|ui| ui.label(RichText::new(text).color(t.text_secondary)));
            return;
        }
        let filtering = !self.filter.trim().is_empty();
        let rows = rows(&self.symbols, &self.collapsed, &self.filter);
        let current = current(&self.symbols, outline.cursor);
        let mut go: Option<usize> = None;
        let mut toggle: Option<usize> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for &i in &rows[range] {
                    let symbol = &self.symbols[i];
                    let (rect, response) = ui::row(ui, current == Some(i));
                    let left = rect.left() + 4.0 + symbol.depth as f32 * INDENT;
                    let parent = !filtering && has_children(&self.symbols, i);
                    if parent {
                        ui::paint_chevron(
                            ui,
                            pos2(left + 8.0, rect.center().y),
                            !self.collapsed.contains(&key(&self.symbols, i)),
                        );
                    }
                    paint_kind(ui, pos2(left + 24.0, rect.center().y), symbol.kind);
                    let end = ui::paint_text(
                        ui,
                        rect,
                        left + 38.0,
                        &symbol.name,
                        t.text,
                        FontId::proportional(13.0),
                    );
                    if !symbol.detail.is_empty() {
                        ui::paint_text(
                            ui,
                            rect,
                            end + 6.0,
                            &symbol.detail,
                            t.text_secondary,
                            FontId::proportional(12.0),
                        );
                    }
                    if response.clicked() {
                        let on_chevron = response
                            .interact_pointer_pos()
                            .is_some_and(|p| p.x < left + 16.0);
                        if parent && on_chevron {
                            toggle = Some(i);
                        } else {
                            go = Some(i);
                        }
                    }
                    if response.double_clicked() && parent {
                        toggle = Some(i);
                    }
                }
            });
        if let Some(i) = toggle {
            self.toggle(i);
        }
        if let Some(i) = go {
            host.select_in_editor(self.symbols[i].range.clone());
        }
    }
}

#[cfg(test)]
#[path = "../../../test/features/structure/mod_tests.rs"]
mod tests;
