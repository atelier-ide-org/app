//! IntelliJ "Islands" look and feel, shared by the IDE and its built-in plugins: theme colors,
//! fonts (Source Sans 3 or Inter; Source Code Pro, JetBrains Mono or Roboto Mono; or the ones of the
//! theme), the IntelliJ icon set (or the icons of the theme) and the widgets egui draws differently.
//!
//! Plugins read the current theme with [`theme`] and draw with the helpers below, so every part
//! of the interface follows the same metrics: 13 px text, 16 px icons, 24 px rows, 4 to 8 px radii.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    ImageSource, Pos2, Rect, Response, RichText, Sense, Shadow, Stroke, StrokeKind, Ui, Vec2,
    load::Bytes, pos2, vec2,
};
use std::{
    borrow::Cow,
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

pub use crate::theme::Theme;

/// Height of tree, list and table rows.
pub const ROW: f32 = 24.0;
/// Size of toolbar icon buttons.
pub const BUTTON: f32 = 26.0;

/// A theme of Atelier, by its place in [`crate::theme::builtin`]; the first one when there is
/// none at that place.
pub fn theme_by_index(index: usize) -> Theme {
    let themes = crate::theme::builtin();
    themes.get(index).unwrap_or(&themes[0]).1
}

fn theme_id() -> egui::Id {
    egui::Id::unique("atelier_theme")
}

/// The theme the interface is drawn with.
pub fn theme(ctx: &egui::Context) -> Theme {
    ctx.data(|d| d.get_temp(theme_id()))
        .unwrap_or_else(|| theme_by_index(0))
}

/// Family of the semibold interface font, for titles.
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// The interface fonts that come with Atelier; the first is the default one.
pub const INTERFACE_FONTS: [&str; 2] = ["Source Sans 3", "Inter"];
/// The monospaced fonts that come with Atelier; the first is the default one.
pub const CODE_FONTS: [&str; 3] = ["Source Code Pro", "JetBrains Mono", "Roboto Mono"];

/// The fonts the user chose: one that comes with Atelier or one installed from the Fonts page.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Fonts {
    pub interface: String,
    pub code: String,
    /// The fonts of the theme, when it has its own, are used in place of the two above.
    pub from_theme: bool,
}

impl Default for Fonts {
    fn default() -> Self {
        Self {
            interface: INTERFACE_FONTS[0].into(),
            code: CODE_FONTS[0].into(),
            from_theme: true,
        }
    }
}

impl Fonts {
    /// The fonts to draw `theme` with: its own where it has some and the user lets it give
    /// them, these otherwise.
    pub fn with_theme(&self, theme: &Theme) -> Self {
        let pick = |own: &str, chosen: &String, builtin: &[&str]| {
            if self.from_theme && !own.is_empty() && has_font(own, builtin) {
                own.to_string()
            } else {
                chosen.clone()
            }
        };
        Self {
            interface: pick(theme.font, &self.interface, &INTERFACE_FONTS),
            code: pick(theme.code_font, &self.code, &CODE_FONTS),
            from_theme: self.from_theme,
        }
    }
}

/// Whether `family` is one of the fonts `builtin` of Atelier or a font the user installed.
pub fn has_font(family: &str, builtin: &[&str]) -> bool {
    builtin.contains(&family) || crate::fonts::installed().iter().any(|f| f.family == family)
}

fn fonts_id() -> egui::Id {
    egui::Id::unique("atelier_fonts")
}

/// Uses these fonts from now on (nothing to do when they already are).
pub fn set_fonts(ctx: &egui::Context, fonts: &Fonts) {
    if ctx.data(|d| d.get_temp::<Fonts>(fonts_id())).as_ref() != Some(fonts) {
        install_fonts(ctx, fonts);
        ctx.data_mut(|d| d.insert_temp(fonts_id(), fonts.clone()));
    }
}

/// The names of the regular and semibold font data of `family`: a font of Atelier, or one the
/// user installed, read from its folder (the default font when it is not there anymore).
fn family_data(
    fonts: &mut FontDefinitions,
    family: &str,
    builtin: &[&str],
) -> (Vec<String>, Vec<String>) {
    if builtin.contains(&family) {
        let semibold = format!("{family} SemiBold");
        let semibold = if fonts.font_data.contains_key(&semibold) {
            semibold
        } else {
            family.to_string()
        };
        return (vec![family.to_string()], vec![semibold]);
    }
    let Some((regular, semibold)) = crate::fonts::load(family) else {
        return family_data(fonts, builtin[0], builtin);
    };
    let mut add = |weight: &str, files: Vec<Vec<u8>>| -> Vec<String> {
        files
            .into_iter()
            .enumerate()
            .map(|(index, bytes)| {
                let name = format!("{family} {weight} {index}");
                fonts
                    .font_data
                    .insert(name.clone(), Arc::new(FontData::from_owned(bytes)));
                name
            })
            .collect()
    };
    let regular = add("Regular", regular);
    let semibold = add("SemiBold", semibold);
    let semibold = if semibold.is_empty() {
        regular.clone()
    } else {
        semibold
    };
    (regular, semibold)
}

fn install_fonts(ctx: &egui::Context, choice: &Fonts) {
    let mut fonts = FontDefinitions::default();
    for (name, bytes) in [
        (
            "Source Sans 3",
            &include_bytes!("../assets/fonts/SourceSans3-Regular.ttf")[..],
        ),
        (
            "Source Sans 3 SemiBold",
            &include_bytes!("../assets/fonts/SourceSans3-Semibold.ttf")[..],
        ),
        (
            "Inter",
            &include_bytes!("../assets/fonts/Inter-Regular.ttf")[..],
        ),
        (
            "Inter SemiBold",
            &include_bytes!("../assets/fonts/Inter-SemiBold.ttf")[..],
        ),
        (
            "Source Code Pro",
            &include_bytes!("../assets/fonts/SourceCodePro-Regular.ttf")[..],
        ),
        (
            "JetBrains Mono",
            &include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf")[..],
        ),
        (
            "Roboto Mono",
            &include_bytes!("../assets/fonts/RobotoMono-Regular.ttf")[..],
        ),
    ] {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // egui's own fonts stay as fallbacks for symbols and emoji.
    let proportional = fonts.families[&FontFamily::Proportional].clone();
    let monospace = fonts.families[&FontFamily::Monospace].clone();
    let with = |first: Vec<String>, rest: &[String]| {
        first
            .into_iter()
            .chain(rest.iter().cloned())
            .collect::<Vec<_>>()
    };
    let (regular, semibold) = family_data(&mut fonts, &choice.interface, &INTERFACE_FONTS);
    fonts
        .families
        .insert(FontFamily::Proportional, with(regular, &proportional));
    fonts.families.insert(
        FontFamily::Name("semibold".into()),
        with(semibold, &proportional),
    );
    let (code, _) = family_data(&mut fonts, &choice.code, &CODE_FONTS);
    let mut mono = with(code, &monospace);
    let first_fallback = mono.len() - monospace.len();
    mono.extend(proportional);
    // The icons of prompts and command-line tools: a Nerd Font installed on the machine, right
    // after the code font, and the symbols of the system last.
    static FALLBACKS: OnceLock<Fallbacks> = OnceLock::new();
    let (nerd, symbols) = FALLBACKS.get_or_init(system_fallbacks);
    if let Some(font) = nerd {
        fonts.font_data.insert("Nerd Font".into(), font.clone());
        mono.insert(first_fallback, "Nerd Font".into());
    }
    if let Some(font) = symbols {
        fonts.font_data.insert("Symbols".into(), font.clone());
        mono.push("Symbols".into());
    }
    fonts.families.insert(FontFamily::Monospace, mono);
    let mut installed = INSTALLED_FONTS.lock().expect("fonts");
    *installed = (installed.0 + 1, Some(Arc::new(fonts.clone())));
    drop(installed);
    ctx.set_fonts(fonts);
}

/// The fonts last installed, and how many times fonts were installed: native plugins draw with
/// the same ones.
static INSTALLED_FONTS: Mutex<(u64, Option<Arc<FontDefinitions>>)> = Mutex::new((0, None));

pub fn installed_fonts() -> (u64, Option<Arc<FontDefinitions>>) {
    INSTALLED_FONTS.lock().expect("fonts").clone()
}

/// A Nerd Font and a font of symbols of the system, when they are there. Shared, not copied,
/// by every installation of the fonts: they weigh megabytes.
type Fallbacks = (Option<Arc<FontData>>, Option<Arc<FontData>>);

/// A Nerd Font installed on the machine (the monospaced regular one first) and a font of
/// symbols of the system (Segoe UI Symbol on Windows), when they are there.
fn system_fallbacks() -> Fallbacks {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    if let Some(windir) = std::env::var_os("WINDIR") {
        dirs.push(std::path::Path::new(&windir).join("Fonts"));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        dirs.push(std::path::Path::new(&local).join("Microsoft/Windows/Fonts"));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let home = std::path::Path::new(&home);
        dirs.extend([
            home.join(".local/share/fonts"),
            home.join(".fonts"),
            home.join("Library/Fonts"),
        ]);
    }
    dirs.extend(
        [
            "/usr/share/fonts",
            "/usr/local/share/fonts",
            "/Library/Fonts",
        ]
        .map(Into::into),
    );
    let mut files = Vec::new();
    let mut pending = dirs;
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    let name = |p: &std::path::PathBuf| {
        p.file_name()
            .map(|n| n.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    };
    let nerd = [
        "nerdfontmono-regular.ttf",
        "nerdfont-regular.ttf",
        "nerdfontmono-regular.otf",
        "nerdfont-regular.otf",
    ]
    .iter()
    .find_map(|end| files.iter().find(|p| name(p).ends_with(end)))
    .and_then(|p| std::fs::read(p).ok());
    let symbols = files
        .iter()
        .find(|p| name(p) == "seguisym.ttf")
        .and_then(|p| std::fs::read(p).ok());
    let shared = |bytes: Vec<u8>| Arc::new(FontData::from_owned(bytes));
    (nerd.map(shared), symbols.map(shared))
}

/// A size of a theme as the whole points egui keeps its radii, blurs and margins in.
pub fn points(size: f32) -> u8 {
    size.round().clamp(0.0, 255.0) as u8
}

/// Applies a theme to egui. Fonts are installed on first use.
pub fn install(ctx: &egui::Context, t: Theme, editor_font_size: f32) {
    if ctx.data(|d| d.get_temp::<Fonts>(fonts_id())).is_none() {
        set_fonts(ctx, &Fonts::default());
    }
    ctx.data_mut(|d| d.insert_temp(theme_id(), t));
    crate::icon_set::use_theme_icons(t.icons);
    let mut v = if t.dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let c = t.components;
    v.panel_fill = t.island;
    v.window_fill = t.paint(c.window.background);
    v.window_stroke = Stroke::new(c.window.border_width, t.paint(c.window.border));
    v.window_corner_radius = CornerRadius::same(points(c.window.radius));
    v.menu_corner_radius = CornerRadius::same(points(c.menu.radius));
    v.window_shadow = Shadow {
        offset: [0, points(c.window.shadow_offset).min(127) as i8],
        blur: points(c.window.shadow_blur),
        spread: 0,
        color: t.paint(c.window.shadow),
    };
    v.popup_shadow = Shadow {
        offset: [0, points(c.menu.shadow_offset).min(127) as i8],
        blur: points(c.menu.shadow_blur),
        spread: 0,
        color: t.paint(c.menu.shadow),
    };
    v.extreme_bg_color = t.paint(c.field.background);
    v.text_edit_bg_color = Some(t.paint(c.field.background));
    v.faint_bg_color = t.hover;
    v.code_bg_color = t.frame;
    v.hyperlink_color = t.link;
    v.warn_fg_color = t.warning;
    v.error_fg_color = t.error;
    v.window_highlight_topmost = false;
    v.selection.bg_fill = t.text_selection;
    v.selection.stroke = Stroke::new(1.0_f32, t.accent);
    v.text_cursor.stroke = Stroke::new(2.0_f32, t.text);
    let radius = CornerRadius::same(points(c.control.radius));
    let control_border = Stroke::new(c.control.border_width, t.paint(c.control.border));
    let (control_hover, control_pressed) = (
        t.paint(c.control.background_hover),
        t.paint(c.control.background_pressed),
    );
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = t.island;
    w.noninteractive.weak_bg_fill = t.island;
    w.noninteractive.bg_stroke = Stroke::new(1.0_f32, t.separator);
    w.noninteractive.fg_stroke = Stroke::new(1.0_f32, t.text);
    w.inactive.bg_fill = t.paint(c.control.background);
    w.inactive.weak_bg_fill = Color32::TRANSPARENT;
    w.inactive.bg_stroke = control_border;
    w.inactive.fg_stroke = Stroke::new(1.0_f32, t.text);
    w.hovered.bg_fill = control_hover;
    w.hovered.weak_bg_fill = control_hover;
    w.hovered.bg_stroke = control_border;
    w.hovered.fg_stroke = Stroke::new(1.0_f32, t.text);
    w.hovered.expansion = 0.0;
    w.active.bg_fill = control_pressed;
    w.active.weak_bg_fill = control_pressed;
    w.active.bg_stroke = Stroke::new(c.control.border_width, t.paint(c.control.border_focus));
    w.active.fg_stroke = Stroke::new(1.0_f32, t.text);
    w.active.expansion = 0.0;
    w.open.bg_fill = control_hover;
    w.open.weak_bg_fill = control_hover;
    w.open.bg_stroke = control_border;
    w.open.fg_stroke = Stroke::new(1.0_f32, t.text);
    for widget in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        widget.corner_radius = radius;
    }
    ctx.set_visuals(v);
    ctx.global_style_mut(|style| {
        use egui::TextStyle;
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(13.0)),
            (TextStyle::Button, FontId::proportional(13.0)),
            (TextStyle::Heading, semibold(15.0)),
            (TextStyle::Monospace, FontId::monospace(editor_font_size)),
        ]
        .into();
        let s = &mut style.spacing;
        s.item_spacing = vec2(8.0, 6.0);
        s.button_padding = vec2(10.0, 4.0);
        s.interact_size = vec2(36.0, 24.0);
        s.menu_margin = egui::Margin::same(points(c.menu.margin).min(127) as i8);
        s.window_margin = egui::Margin::same(points(c.window.margin).min(127) as i8);
        s.indent = 18.0;
        s.icon_width = 15.0;
        s.icon_spacing = 6.0;
        s.combo_height = 300.0;
        // Scroll bars as IntelliJ draws them: a translucent thumb over the content, thin until
        // the pointer is on it, without a track behind it. The thumb takes the color of the
        // text, so it was nearly white on a dark theme at the opacity egui gives it.
        s.scroll = egui::style::ScrollStyle {
            bar_width: c.scrollbar.width,
            floating_width: c.scrollbar.idle_width,
            floating_allocated_width: 0.0,
            // Off the edge of the panel and of its rounded corners.
            bar_outer_margin: 2.0,
            // A long file keeps a thumb that can be seen and grabbed.
            handle_min_length: c.scrollbar.min_length,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            active_handle_opacity: c.scrollbar.opacity.min(1.0),
            interact_handle_opacity: c.scrollbar.opacity_hover.min(1.0),
            ..egui::style::ScrollStyle::floating()
        };
        style.interaction.selectable_labels = false;
    });
}

// ---- Icons ------------------------------------------------------------------------------

/// An IntelliJ icon for the current theme. Unknown names fall back to a neutral dot.
/// An icon of the interface or of a plugin (see `icon_set`) for the theme. Unknown names fall
/// back to a neutral dot.
pub fn icon_source(name: &str, dark: bool) -> ImageSource<'static> {
    crate::icon_set::source(name, dark)
        .or_else(|| crate::icon_set::source("moreHorizontal", dark))
        .expect("embedded icon")
}

/// The icon redrawn in white, for icons placed on an accent background.
pub fn icon_on_accent(name: &str) -> ImageSource<'static> {
    static CACHE: OnceLock<Mutex<HashMap<String, &'static [u8]>>> = OnceLock::new();
    // By its address and not by its name: a theme may draw its own icon under that name.
    let ImageSource::Bytes {
        bytes: Bytes::Static(bytes),
        uri: source,
    } = icon_source(name, true)
    else {
        return icon_source(name, true);
    };
    let mut cache = CACHE
        .get_or_init(Default::default)
        .lock()
        .expect("icon cache");
    let white = *cache.entry(source.to_string()).or_insert_with(|| {
        let svg = String::from_utf8_lossy(bytes)
            .replace("#CED0D6", "#FFFFFF")
            .replace("#DFE1E5", "#FFFFFF");
        Box::leak(svg.into_bytes().into_boxed_slice())
    });
    ImageSource::Bytes {
        uri: Cow::Owned(format!(
            "bytes://ui-white/{}",
            source.trim_start_matches("bytes://")
        )),
        bytes: Bytes::Static(white),
    }
}

/// A 16 px icon image for the current theme.
pub fn icon(ui: &Ui, name: &str) -> egui::Image<'static> {
    egui::Image::new(icon_source(name, theme(ui.ctx()).dark)).fit_to_exact_size(vec2(16.0, 16.0))
}

pub fn paint_icon(ui: &Ui, name: &str, rect: Rect) {
    icon(ui, name).paint_at(ui, rect);
}

// ---- Widgets ----------------------------------------------------------------------------

/// Says that what `ui` holds is drawn over the backdrop of the window (the title bar, the
/// stripes, the status bar), where the glow of the project shows: the flat controls there get
/// veils for backgrounds (see [`flat_fills`]). Kept in the style of the ui, as a panel color no
/// panel has: the uis made inside it know it too, the popups opened from it do not.
pub fn over_backdrop(ui: &mut Ui) {
    ui.visuals_mut().panel_fill = Color32::TRANSPARENT;
}

/// The backgrounds of a flat control: under the pointer, pressed, and selected or open. The
/// colors of the theme; over the backdrop, veils that let its glow through, where those colors
/// were dull patches on it.
pub fn flat_fills(ui: &Ui) -> FlatFills {
    let t = theme(ui.ctx());
    if ui.visuals().panel_fill != Color32::TRANSPARENT {
        let button = t.components.icon_button;
        return FlatFills {
            hover: t.paint(button.background_hover),
            pressed: t.paint(button.background_pressed),
            open: t.paint(button.background_selected),
        };
    }
    let (veil, strength) = if t.dark {
        (Color32::WHITE, 1.0)
    } else {
        (Color32::BLACK, 0.7)
    };
    FlatFills {
        hover: veil.gamma_multiply(0.09 * strength),
        pressed: veil.gamma_multiply(0.16 * strength),
        open: veil.gamma_multiply(0.13 * strength),
    }
}

pub struct FlatFills {
    pub hover: Color32,
    pub pressed: Color32,
    pub open: Color32,
}

/// Background of a hovered or pressed flat control.
pub fn paint_hover(ui: &Ui, rect: Rect, response: &Response, selected: bool) {
    let fills = flat_fills(ui);
    let fill = if response.is_pointer_button_down_on() {
        fills.pressed
    } else if selected {
        fills.open
    } else if response.hovered() {
        fills.hover
    } else {
        return;
    };
    let radius = theme(ui.ctx()).components.icon_button.radius;
    ui.painter().rect_filled(rect, radius, fill);
}

/// Toolbar button: a 16 px icon, a rounded background on hover, a tooltip.
pub fn icon_button(ui: &mut Ui, name: &str, tooltip: &str) -> Response {
    icon_toggle(ui, name, false, tooltip)
}

pub fn icon_toggle(ui: &mut Ui, name: &str, selected: bool, tooltip: &str) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(BUTTON), Sense::click());
    paint_hover(ui, rect, &response, selected);
    paint_icon(
        ui,
        name,
        Rect::from_center_size(rect.center(), Vec2::splat(16.0)),
    );
    if tooltip.is_empty() {
        response
    } else {
        response.on_hover_text(tooltip)
    }
}

/// Disabled-looking icon button that cannot be clicked.
pub fn icon_button_enabled(ui: &mut Ui, name: &str, enabled: bool, tooltip: &str) -> Response {
    ui.add_enabled_ui(enabled, |ui| icon_button(ui, name, tooltip))
        .inner
}

/// Flat button with an icon and a label, as in tool window toolbars and title bar widgets.
pub fn icon_text_button(ui: &mut Ui, name: Option<&str>, text: &str, chevron: bool) -> Response {
    let t = theme(ui.ctx());
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), FontId::proportional(13.0), t.text);
    let icon_w = if name.is_some() { 22.0 } else { 0.0 };
    let chevron_w = if chevron { 18.0 } else { 0.0 };
    let size = vec2(16.0 + icon_w + galley.size().x + chevron_w, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    paint_hover(ui, rect, &response, false);
    let mut x = rect.left() + 8.0;
    if let Some(name) = name {
        paint_icon(
            ui,
            name,
            Rect::from_min_size(pos2(x, rect.center().y - 8.0), Vec2::splat(16.0)),
        );
        x += icon_w;
    }
    ui.painter().galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley.clone(),
        t.text,
    );
    if chevron {
        let cx = x + galley.size().x + 4.0;
        paint_icon(
            ui,
            "chevronDown",
            Rect::from_min_size(pos2(cx, rect.center().y - 8.0), Vec2::splat(16.0)),
        );
    }
    response
}

fn text_button(ui: &mut Ui, text: &str, primary: bool) -> Response {
    let t = theme(ui.ctx());
    let (plain, main) = (t.components.button, t.components.primary_button);
    let (color, padding, min_width, height) = if primary {
        (
            t.paint(main.text),
            main.padding,
            main.min_width,
            main.height,
        )
    } else {
        (
            t.paint(plain.text),
            plain.padding,
            plain.min_width,
            plain.height,
        )
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), FontId::proportional(13.0), color);
    let size = vec2((galley.size().x + 2.0 * padding).max(min_width), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let hovered = response.hovered() && enabled;
    let painter = ui.painter();
    if primary {
        let fill = t.paint(if hovered {
            main.background_hover
        } else {
            main.background
        });
        painter.rect_filled(
            rect,
            main.radius,
            if enabled {
                fill
            } else {
                fill.gamma_multiply(0.5)
            },
        );
    } else {
        let fill = t.paint(if hovered {
            plain.background_hover
        } else {
            plain.background
        });
        painter.rect(
            rect,
            plain.radius,
            fill,
            Stroke::new(plain.border_width, t.paint(plain.border)),
            StrokeKind::Inside,
        );
    }
    let color = if enabled { color } else { t.text_disabled };
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
    response
}

/// Blue button of the main action of a dialog or a tool window.
pub fn primary_button(ui: &mut Ui, text: &str) -> Response {
    text_button(ui, text, true)
}

/// Outlined button.
pub fn button(ui: &mut Ui, text: &str) -> Response {
    text_button(ui, text, false)
}

/// IntelliJ checkbox: blue when checked. `None` draws the indeterminate state.
pub fn check_state(ui: &mut Ui, state: Option<bool>, text: &str) -> Response {
    let t = theme(ui.ctx());
    let galley = (!text.is_empty()).then(|| {
        ui.painter()
            .layout_no_wrap(text.into(), FontId::proportional(13.0), t.text)
    });
    let style = t.components.checkbox;
    let size = style.size;
    // The tick is drawn for a box of 16 points, and grows with it.
    let scale = size / 16.0;
    let width = size + galley.as_ref().map_or(0.0, |g| g.size().x + 8.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2(width, (size + 6.0).max(22.0)), Sense::click());
    let boxed = Rect::from_min_size(
        pos2(rect.left(), rect.center().y - size / 2.0),
        Vec2::splat(size),
    );
    let painter = ui.painter();
    let on = state != Some(false);
    if on {
        painter.rect_filled(
            boxed,
            style.radius,
            t.paint(if response.hovered() {
                style.checked_hover
            } else {
                style.checked
            }),
        );
        let stroke = Stroke::new(1.6 * scale, t.paint(style.mark));
        if state.is_none() {
            painter.line_segment(
                [
                    boxed.center() - vec2(4.0, 0.0) * scale,
                    boxed.center() + vec2(4.0, 0.0) * scale,
                ],
                stroke,
            );
        } else {
            let c = boxed.center();
            painter.line_segment(
                [c + vec2(-4.0, 0.0) * scale, c + vec2(-1.2, 3.0) * scale],
                stroke,
            );
            painter.line_segment(
                [c + vec2(-1.2, 3.0) * scale, c + vec2(4.2, -3.2) * scale],
                stroke,
            );
        }
    } else {
        let border = t.paint(if response.hovered() {
            style.border_hover
        } else {
            style.border
        });
        painter.rect(
            boxed,
            style.radius,
            t.paint(style.background),
            Stroke::new(style.border_width, border),
            StrokeKind::Inside,
        );
    }
    if let Some(galley) = galley {
        painter.galley(
            pos2(boxed.right() + 8.0, rect.center().y - galley.size().y / 2.0),
            galley,
            t.text,
        );
    }
    response
}

pub fn checkbox(ui: &mut Ui, value: &mut bool, text: &str) -> Response {
    let mut response = check_state(ui, Some(*value), text);
    if response.clicked() {
        *value = !*value;
        response.mark_changed();
    }
    response
}

/// Radio button with the IntelliJ look.
pub fn radio(ui: &mut Ui, selected: bool, text: &str) -> Response {
    let t = theme(ui.ctx());
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), FontId::proportional(13.0), t.text);
    let style = t.components.radio;
    let size = style.size;
    let (rect, response) = ui.allocate_exact_size(
        vec2(size + 8.0 + galley.size().x, (size + 6.0).max(22.0)),
        Sense::click(),
    );
    let center = pos2(rect.left() + size / 2.0, rect.center().y);
    let painter = ui.painter();
    if selected {
        painter.circle_filled(center, size / 2.0, t.paint(style.checked));
        painter.circle_filled(center, size * 3.0 / 16.0, t.paint(style.mark));
    } else {
        let border = t.paint(if response.hovered() {
            style.border_hover
        } else {
            style.border
        });
        painter.circle(
            center,
            size / 2.0 - style.border_width / 2.0,
            t.paint(style.background),
            Stroke::new(style.border_width, border),
        );
    }
    painter.galley(
        pos2(
            rect.left() + size + 8.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        t.text,
    );
    response
}

pub fn radio_value<T: PartialEq>(ui: &mut Ui, current: &mut T, value: T, text: &str) -> Response {
    let mut response = radio(ui, *current == value, text);
    if response.clicked() && *current != value {
        *current = value;
        response.mark_changed();
    }
    response
}

/// Rounded search field with a magnifier, as in IntelliJ popups and tool windows.
pub fn search_field(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let t = theme(ui.ctx());
    let style = t.components.field;
    let (rect, _) = ui.allocate_exact_size(vec2(width, style.height), Sense::hover());
    let edit = egui::TextEdit::singleline(text)
        .hint_text(hint)
        // egui ignores `TextEdit::margin` once a frame is given: the padding that keeps
        // the text clear of the magnifier must be the frame's own inner margin.
        .frame(egui::Frame::NONE.inner_margin(egui::Margin {
            left: 28,
            right: 8,
            top: 0,
            bottom: 0,
        }))
        .align(egui::Align2::LEFT_CENTER);
    let response = ui.put(rect, edit);
    let border = t.paint(if response.has_focus() {
        style.border_focus
    } else {
        style.border
    });
    ui.painter().rect_stroke(
        rect,
        style.radius,
        Stroke::new(style.border_width, border),
        StrokeKind::Inside,
    );
    paint_icon(
        ui,
        "search",
        Rect::from_min_size(
            pos2(rect.left() + 8.0, rect.center().y - 8.0),
            Vec2::splat(16.0),
        ),
    );
    response
}

/// Chevron of a tree node, 16 px, pointing right or down.
pub fn paint_chevron(ui: &Ui, center: Pos2, open: bool) {
    let name = if open { "chevronDown" } else { "chevronRight" };
    paint_icon(ui, name, Rect::from_center_size(center, Vec2::splat(16.0)));
}

/// A full-width row of a tree or list. Paints the hover and selection background.
pub fn row(ui: &mut Ui, selected: bool) -> (Rect, Response) {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    paint_row(ui, rect, selected, response.hovered());
    (rect, response)
}

pub fn paint_row(ui: &Ui, rect: Rect, selected: bool, hovered: bool) {
    let t = theme(ui.ctx());
    let style = t.components.row;
    let fill = if selected {
        style.background_selected
    } else if hovered {
        style.background_hover
    } else {
        return;
    };
    ui.painter().rect_filled(
        rect.shrink2(vec2(style.inset, 0.0)),
        style.radius,
        t.paint(fill),
    );
}

/// The background of a tab of the editor or of the terminal: the active one, or the one under
/// the pointer.
pub fn paint_tab(ui: &Ui, rect: Rect, active: bool, hovered: bool) {
    let t = theme(ui.ctx());
    let style = t.components.tab;
    if active {
        ui.painter().rect(
            rect,
            style.radius,
            t.paint(style.background_active),
            Stroke::new(style.border_width, t.paint(style.border_active)),
            StrokeKind::Inside,
        );
    } else if hovered {
        ui.painter()
            .rect_filled(rect, style.radius, t.paint(style.background_hover));
    }
}

/// Text drawn left-aligned and vertically centered in a row; returns its right edge.
pub fn paint_text(ui: &Ui, rect: Rect, x: f32, text: &str, color: Color32, font: FontId) -> f32 {
    let galley = ui.painter().layout_no_wrap(text.into(), font, color);
    let width = galley.size().x;
    ui.painter().with_clip_rect(rect).galley(
        pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
    x + width
}

/// Text on one line, cut with `…` when it is wider than `max_width`.
pub fn elided(
    ui: &Ui,
    text: &str,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap = egui::text::TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    ui.painter().layout_job(job)
}

/// Rounded label, e.g. a branch or tag on a commit.
pub fn paint_badge(
    ui: &Ui,
    painter: &egui::Painter,
    x: f32,
    center_y: f32,
    text: &str,
    color: Color32,
) -> f32 {
    let galley = painter.layout_no_wrap(text.into(), FontId::proportional(11.5), color);
    let rect = Rect::from_min_size(
        pos2(x, center_y - galley.size().y / 2.0 - 2.0),
        galley.size() + vec2(10.0, 4.0),
    );
    painter.rect(
        rect,
        theme(ui.ctx()).components.badge.radius,
        color.gamma_multiply(0.14),
        Stroke::new(1.0_f32, color.gamma_multiply(0.5)),
        StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(5.0, 2.0), galley, color);
    rect.right()
}

/// Small secondary title inside a tool window or dialog.
pub fn section(ui: &mut Ui, text: &str) {
    let t = theme(ui.ctx());
    ui.label(
        RichText::new(text)
            .font(semibold(12.0))
            .color(t.text_secondary),
    );
}

/// Title row of a dialog.
/// The frame of a dialog, as the `window` component of the theme says: its background, its
/// border, its rounding, its shadow and the room around what it holds.
pub fn dialog_frame(ctx: &egui::Context) -> egui::Frame {
    let t = theme(ctx);
    let window = t.components.window;
    egui::Frame::new()
        .fill(t.paint(window.background))
        .stroke(Stroke::new(window.border_width, t.paint(window.border)))
        .corner_radius(CornerRadius::same(points(window.radius)))
        .inner_margin(egui::Margin::same(points(window.margin).min(127) as i8))
        .shadow(Shadow {
            offset: [0, points(window.shadow_offset).min(127) as i8],
            blur: points(window.shadow_blur),
            spread: 0,
            color: t.paint(window.shadow),
        })
}

/// A dialog over the window, in the frame of the theme.
pub fn modal(ctx: &egui::Context, id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id)).frame(dialog_frame(ctx))
}

pub fn dialog_title(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).font(semibold(15.0)));
    ui.add_space(6.0);
}

/// Buttons of a dialog, right-aligned, the primary one last as in IntelliJ on Windows.
/// Enter confirms and Escape cancels. Returns (confirmed, cancelled).
pub fn dialog_buttons(ui: &mut Ui, primary: &str) -> (bool, bool) {
    ui.add_space(10.0);
    let mut ok = ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift);
    let mut cancel = ui.input(|i| i.key_pressed(egui::Key::Escape));
    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        cancel |= button(ui, tr!("cancel")).clicked();
        ok |= primary_button(ui, primary).clicked();
    });
    (ok, cancel)
}

// ---- Menus --------------------------------------------------------------------------------

/// Width menus open at.
pub const MENU_WIDTH: f32 = 230.0;

/// Call first in a context menu or popup: sets the width and tightens the spacing.
pub fn menu_begin(ui: &mut Ui) {
    ui.set_min_width(MENU_WIDTH);
    ui.spacing_mut().item_spacing = vec2(0.0, 1.0);
}

/// A menu entry: optional icon, label, optional shortcut on the right. `danger` colors it as
/// an error (delete…). Closes the menu on click, as the caller reads `clicked()`.
pub fn menu_item(
    ui: &mut Ui,
    icon: Option<&str>,
    label: &str,
    shortcut: Option<&str>,
    danger: bool,
) -> Response {
    menu_entry(ui, icon, label, shortcut, danger, true)
}

pub fn menu_entry(
    ui: &mut Ui,
    icon: Option<&str>,
    label: &str,
    shortcut: Option<&str>,
    danger: bool,
    enabled: bool,
) -> Response {
    let t = theme(ui.ctx());
    let width = ui.available_width().max(MENU_WIDTH - 12.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let style = t.components.menu;
    let (rect, response) = ui.allocate_exact_size(vec2(width, style.item_height), sense);
    if enabled && response.hovered() {
        ui.painter()
            .rect_filled(rect, style.item_radius, t.paint(style.item_hover));
    }
    let color = match (enabled, danger) {
        (false, _) => t.text_secondary.gamma_multiply(0.6),
        (true, true) => t.error,
        (true, false) => t.text,
    };
    if let Some(icon) = icon {
        let slot =
            Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(16.0, 16.0));
        let image = self::icon(ui, icon);
        if enabled {
            image.paint_at(ui, slot);
        } else {
            image
                .tint(Color32::from_white_alpha(100))
                .paint_at(ui, slot);
        }
    }
    ui.painter().text(
        pos2(rect.left() + 34.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(13.0),
        color,
    );
    if let Some(shortcut) = shortcut {
        ui.painter().text(
            pos2(rect.right() - 12.0, rect.center().y),
            Align2::RIGHT_CENTER,
            shortcut,
            FontId::proportional(12.0),
            t.text_secondary,
        );
    }
    response
}

/// Thin line between groups of entries.
pub fn menu_separator(ui: &mut Ui) {
    let t = theme(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(
        rect.left() + 8.0..=rect.right() - 8.0,
        rect.center().y,
        // Not `separator` in the themes of Atelier: it is the background of a popup, or
        // close to it.
        Stroke::new(1.0_f32, t.paint(t.components.menu.separator)),
    );
}

/// Small grey title of a group of entries.
pub fn menu_title(ui: &mut Ui, text: &str) {
    let t = theme(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    ui.painter().text(
        pos2(rect.left() + 10.0, rect.center().y + 2.0),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(11.5),
        t.text_secondary,
    );
}

/// Text with a vertical separator before, as between status bar widgets.
pub fn status_text(ui: &mut Ui, text: &str) -> Response {
    let t = theme(ui.ctx());
    let galley =
        ui.painter()
            .layout_no_wrap(text.into(), FontId::proportional(12.5), t.text_secondary);
    let (rect, response) =
        ui.allocate_exact_size(vec2(galley.size().x + 14.0, 24.0), Sense::click());
    paint_hover(ui, rect, &response, false);
    ui.painter().galley(
        rect.center() - galley.size() / 2.0,
        galley,
        t.text_secondary,
    );
    response
}

/// Status bar text of a fixed width, the one `widest` needs, aligned right: a value that changes
/// every second (memory, processor) must not push its neighbours around.
pub fn status_text_fixed(ui: &mut Ui, text: &str, widest: &str) -> Response {
    let t = theme(ui.ctx());
    let font = FontId::proportional(12.5);
    let width = ui
        .painter()
        .layout_no_wrap(widest.into(), font.clone(), t.text_secondary)
        .size()
        .x;
    let galley = ui
        .painter()
        .layout_no_wrap(text.into(), font, t.text_secondary);
    let (rect, response) = ui.allocate_exact_size(
        vec2(width.max(galley.size().x) + 14.0, 24.0),
        Sense::hover(),
    );
    ui.painter().galley(
        egui::pos2(
            rect.right() - 7.0 - galley.size().x,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        t.text_secondary,
    );
    response
}

/// Paints `text` centered in `rect`, in the secondary color.
pub fn paint_centered(ui: &Ui, rect: Rect, text: &str) {
    let t = theme(ui.ctx());
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(13.0),
        t.text_secondary,
    );
}

#[cfg(test)]
#[path = "../test/ui/tests.rs"]
mod tests;
