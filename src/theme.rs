//! The themes of the IDE. A theme is the colors of the interface, of the code and of the
//! terminal, and the look of each component (its shape, its sizes, its colors in each state),
//! written in a JSON file. Some come with Atelier (the files of `src/themes/builtin`, see
//! [`builtin`]); the others are the files of the `themes` folder of the data folder of Atelier,
//! read again when they change:
//!
//! ```json
//! {
//!   "name": "Midnight",
//!   "base": "Islands Dark",
//!   "colors": { "accent": "#7C5CFF", "island": "#101014" },
//!   "syntax": { "keyword": "#FF79C6" },
//!   "terminal": { "red": "#FF5555" },
//!   "fonts": { "interface": "Inter", "code": "Roboto Mono" },
//!   "icons": "midnight-icons",
//!   "components": {
//!     "button": { "radius": 14, "height": 32, "background": "accent", "text": "#FFFFFF" },
//!     "tab": { "radius": 0 }
//!   }
//! }
//! ```
//!
//! A file only says what differs from its base, one of the themes of Atelier. Without a base,
//! `"dark": false` starts from the light theme and anything else from the dark one.
//!
//! A property of a component is a number of points or a color: its own (`"#RRGGBB"`), or one
//! of `colors` by its name (`"accent"`), which it then follows. The components and their
//! properties are those of [`Components`]; `src/themes/builtin/islands/theme.json` gives them all.
//!
//! `fonts` names the font of the interface and the one of the code: a font of Atelier or one
//! installed from the Fonts page. Without it, or with an empty name, the font is the one chosen
//! in the settings.
//!
//! `icons` is a folder next to the theme file, with the icons the theme draws in place of the
//! ones of Atelier, named as they are (`search.svg` for every theme, `search.dark.svg` and
//! `search.light.svg` for the dark or the light ones; see `assets/icons/ui`). The icons the
//! folder does not have stay the ones of Atelier. It can also be the name of a theme of Atelier
//! (`"Material"`), for its icons, and `""` for the icons of Atelier.

use eframe::egui::Color32;
use serde_json::{Map, Value};
use std::{
    collections::HashSet,
    fs,
    path::{Component, Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::SystemTime,
};

/// The colors of the code in the editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Syntax {
    pub text: Color32,
    pub keyword: Color32,
    pub string: Color32,
    pub number: Color32,
    pub comment: Color32,
    /// Documentation comments.
    pub doc: Color32,
    pub function: Color32,
    pub constant: Color32,
    pub annotation: Color32,
    pub tag: Color32,
    pub attribute: Color32,
    /// Keys of JSON, YAML and TOML, properties of CSS.
    pub key: Color32,
    pub escape: Color32,
}

/// The 16 colors of the terminal: the 8 of ANSI, then their bright ones.
pub type Terminal = [Color32; 16];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theme {
    pub dark: bool,
    /// Title bar, tool window stripes, status bar and the gaps between islands.
    pub frame: Color32,
    /// Tool windows and editor.
    pub island: Color32,
    pub popup: Color32,
    /// Borders of controls and of the active editor tab.
    pub border: Color32,
    pub separator: Color32,
    pub hover: Color32,
    pub pressed: Color32,
    /// Selected row in a focused tree or list.
    pub selection: Color32,
    /// Selected row when the list is not focused.
    pub selection_inactive: Color32,
    /// Button of an open tool window that does not have the focus.
    pub tool_open: Color32,
    /// Primary buttons, focused tool window button, focus rings.
    pub accent: Color32,
    pub accent_hover: Color32,
    pub text: Color32,
    pub text_secondary: Color32,
    pub text_disabled: Color32,
    pub link: Color32,
    pub line_number: Color32,
    pub line_number_current: Color32,
    pub caret_row: Color32,
    /// The line the debugged program is stopped at.
    pub execution_row: Color32,
    pub text_selection: Color32,
    pub field: Color32,
    // File status colors.
    pub modified: Color32,
    pub added: Color32,
    pub deleted: Color32,
    pub unversioned: Color32,
    pub conflict: Color32,
    // Diff backgrounds.
    pub diff_inserted: Color32,
    pub diff_deleted: Color32,
    pub diff_modified: Color32,
    pub diff_empty: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub error: Color32,
    pub syntax: Syntax,
    pub terminal: Terminal,
    /// The shapes, the sizes and the colors of each component.
    pub components: Components,
    /// The family of the font of the interface and of the one of the code; empty for the one
    /// chosen in the settings.
    pub font: &'static str,
    pub code_font: &'static str,
    /// The icons drawn in place of the ones of Atelier, as [`crate::icon_set::use_theme_icons`]
    /// names them: `theme/material/icons` for those of a theme of Atelier, a folder for those
    /// of a theme of the user. Empty for the icons of Atelier.
    pub icons: &'static str,
}

/// A text kept for the life of the IDE, so that a [`Theme`] stays a value that is copied. The
/// same text is kept once: the names of fonts and the folders of icons of the themes are few.
fn intern(text: &str) -> &'static str {
    static KEPT: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    if text.is_empty() {
        return "";
    }
    let mut kept = KEPT
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(known) = kept.get(text) {
        return known;
    }
    let text: &'static str = Box::leak(text.to_string().into_boxed_str());
    kept.insert(text);
    text
}

impl Theme {
    /// The color a component is painted with.
    pub fn paint(&self, paint: Paint) -> Color32 {
        match paint {
            Paint::Color(color) => color,
            Paint::Ref(key) => self.get(key).unwrap_or(Color32::TRANSPARENT),
            Paint::Unset => Color32::TRANSPARENT,
        }
    }
}

/// A color of a component: its own, or one of the colors of the interface by its name
/// (`"accent"`), which it follows when a theme changes that color.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Paint {
    /// Not given yet, in a theme of Atelier that is being read.
    Unset,
    Color(Color32),
    Ref(&'static str),
}

/// What a property of a component is: a number of points (or an opacity), or a color.
trait Prop: Copy {
    const UNSET: Self;
    fn read(value: &Value) -> Option<Self>;
    fn write(&self) -> Value;
    fn is_set(&self) -> bool;
}

impl Prop for f32 {
    const UNSET: Self = f32::NAN;

    fn read(value: &Value) -> Option<Self> {
        let number = value.as_f64()?;
        (0.0..=1000.0).contains(&number).then_some(number as f32)
    }

    fn write(&self) -> Value {
        // As it was written: 0.22 and not 0.2199999988079071.
        let number: f64 = self.to_string().parse().unwrap_or_default();
        if number.fract() == 0.0 {
            Value::from(number as i64)
        } else {
            Value::from(number)
        }
    }

    fn is_set(&self) -> bool {
        !self.is_nan()
    }
}

impl Prop for Paint {
    const UNSET: Self = Paint::Unset;

    fn read(value: &Value) -> Option<Self> {
        let text = value.as_str()?.trim();
        if text.starts_with('#') {
            return parse_color(text).map(Paint::Color);
        }
        let colors = BLANK.values();
        let (key, _) = colors.iter().find(|(key, _)| *key == text)?;
        Some(Paint::Ref(key))
    }

    fn write(&self) -> Value {
        match self {
            Paint::Unset => Value::Null,
            Paint::Color(color) => Value::String(format_color(*color)),
            Paint::Ref(key) => Value::String((*key).into()),
        }
    }

    fn is_set(&self) -> bool {
        *self != Paint::Unset
    }
}

/// What became of a property a theme file gives to a component.
enum Set {
    Done,
    /// The value is not a number or a color.
    Invalid,
    /// No such component, or no such property.
    Unknown,
}

/// The components and their properties, as a theme file names them.
macro_rules! components {
    ($(
        $(#[$doc:meta])*
        $field:ident: $name:ident { $($(#[$prop_doc:meta])* $prop:ident: $ty:ty),* $(,)? }
    )*) => {
        $(
            $(#[$doc])*
            #[derive(Clone, Copy, Debug, PartialEq)]
            pub struct $name {
                $($(#[$prop_doc])* pub $prop: $ty,)*
            }
        )*

        /// The look of each component: see the files of `src/themes/builtin`.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Components {
            $(pub $field: $name,)*
        }

        impl Components {
            const UNSET: Self = Self {
                $($field: $name { $($prop: <$ty as Prop>::UNSET,)* },)*
            };

            fn set(&mut self, component: &str, prop: &str, value: &Value) -> Set {
                match (component, prop) {
                    $($(
                        (stringify!($field), stringify!($prop)) => {
                            match <$ty as Prop>::read(value) {
                                Some(read) => {
                                    self.$field.$prop = read;
                                    Set::Done
                                }
                                None => Set::Invalid,
                            }
                        }
                    )*)*
                    _ => Set::Unknown,
                }
            }

            /// Every property of every component, with whether it was given.
            #[allow(clippy::type_complexity)]
            fn values(&self) -> Vec<(&'static str, Vec<(&'static str, Value, bool)>)> {
                vec![$((
                    stringify!($field),
                    vec![$((
                        stringify!($prop),
                        self.$field.$prop.write(),
                        self.$field.$prop.is_set(),
                    ),)*],
                ),)*]
            }
        }
    };
}

components! {
    /// Outlined buttons.
    button: Button {
        radius: f32,
        height: f32,
        /// The room on each side of the text.
        padding: f32,
        min_width: f32,
        border_width: f32,
        background: Paint,
        background_hover: Paint,
        border: Paint,
        text: Paint,
    }
    /// The button of the main action of a dialog or a tool window.
    primary_button: PrimaryButton {
        radius: f32,
        height: f32,
        padding: f32,
        min_width: f32,
        background: Paint,
        background_hover: Paint,
        text: Paint,
    }
    /// The flat buttons of the toolbars, of the title bar and of the status bar.
    icon_button: IconButton {
        radius: f32,
        background_hover: Paint,
        background_pressed: Paint,
        /// Selected, or with its menu open.
        background_selected: Paint,
    }
    checkbox: Checkbox {
        size: f32,
        radius: f32,
        border_width: f32,
        background: Paint,
        border: Paint,
        border_hover: Paint,
        checked: Paint,
        checked_hover: Paint,
        /// The tick.
        mark: Paint,
    }
    radio: Radio {
        size: f32,
        border_width: f32,
        background: Paint,
        border: Paint,
        border_hover: Paint,
        checked: Paint,
        /// The dot.
        mark: Paint,
    }
    /// Text and search fields.
    field: Field {
        radius: f32,
        height: f32,
        border_width: f32,
        background: Paint,
        border: Paint,
        border_focus: Paint,
    }
    /// Drop-down lists and the other controls.
    control: Control {
        radius: f32,
        border_width: f32,
        background: Paint,
        background_hover: Paint,
        background_pressed: Paint,
        border: Paint,
        border_focus: Paint,
    }
    /// The rows of trees and lists.
    row: Row {
        radius: f32,
        /// The room between the sides of the list and the background of a row.
        inset: f32,
        background_hover: Paint,
        background_selected: Paint,
    }
    /// The tabs of the editor and of the terminal.
    tab: Tab {
        radius: f32,
        border_width: f32,
        background_active: Paint,
        background_hover: Paint,
        border_active: Paint,
    }
    /// The panels of the tool windows and of the editor.
    island: Island {
        radius: f32,
    }
    /// Menus and their entries.
    menu: Menu {
        radius: f32,
        margin: f32,
        item_height: f32,
        item_radius: f32,
        item_hover: Paint,
        separator: Paint,
        shadow: Paint,
        shadow_blur: f32,
        shadow_offset: f32,
    }
    /// Dialogs and floating windows.
    window: Window {
        radius: f32,
        margin: f32,
        border_width: f32,
        background: Paint,
        border: Paint,
        shadow: Paint,
        shadow_blur: f32,
        shadow_offset: f32,
    }
    /// The popups of the code: completion, documentation, parameters, lists of actions.
    popup: Popup {
        radius: f32,
        border_width: f32,
        row_radius: f32,
        background: Paint,
        border: Paint,
        row_selected: Paint,
    }
    /// The framed blocks: cards of a list, panels of a page, the places a tab is dropped at.
    card: Card {
        radius: f32,
    }
    /// The buttons of the tool windows, on the sides of the window.
    tool_button: ToolButton {
        radius: f32,
    }
    /// The code itself.
    editor: Editor {
        caret_width: f32,
        /// The previews of colors, gradients and curves in the code.
        swatch_radius: f32,
    }
    scrollbar: Scrollbar {
        /// Under the pointer, and away from it.
        width: f32,
        idle_width: f32,
        min_length: f32,
        /// Of the thumb, from 0 to 1: away from the pointer, and under it.
        opacity: f32,
        opacity_hover: f32,
    }
    /// The labels of branches, tags and counts.
    badge: Badge {
        radius: f32,
    }
}

/// The names of the colors of a struct, as a theme file writes them, and the way to them.
macro_rules! color_keys {
    ($owner:ty, [$($field:ident),* $(,)?]) => {
        impl $owner {
            fn slot(&mut self, key: &str) -> Option<&mut Color32> {
                match key {
                    $(stringify!($field) => Some(&mut self.$field),)*
                    _ => None,
                }
            }

            fn values(&self) -> Vec<(&'static str, Color32)> {
                vec![$((stringify!($field), self.$field)),*]
            }

            /// The color named `key`. Only the colors of the interface are asked by name.
            #[allow(dead_code)]
            fn get(&self, key: &str) -> Option<Color32> {
                match key {
                    $(stringify!($field) => Some(self.$field),)*
                    _ => None,
                }
            }
        }
    };
}

color_keys!(
    Theme,
    [
        frame,
        island,
        popup,
        border,
        separator,
        hover,
        pressed,
        selection,
        selection_inactive,
        tool_open,
        accent,
        accent_hover,
        text,
        text_secondary,
        text_disabled,
        link,
        line_number,
        line_number_current,
        caret_row,
        execution_row,
        text_selection,
        field,
        modified,
        added,
        deleted,
        unversioned,
        conflict,
        diff_inserted,
        diff_deleted,
        diff_modified,
        diff_empty,
        success,
        warning,
        error,
    ]
);

color_keys!(
    Syntax,
    [
        text, keyword, string, number, comment, doc, function, constant, annotation, tag,
        attribute, key, escape,
    ]
);

/// The names of the colors of the terminal, in the order of [`Terminal`].
pub const TERMINAL_KEYS: [&str; 16] = [
    "black",
    "red",
    "green",
    "yellow",
    "blue",
    "magenta",
    "cyan",
    "white",
    "bright_black",
    "bright_red",
    "bright_green",
    "bright_yellow",
    "bright_blue",
    "bright_magenta",
    "bright_cyan",
    "bright_white",
];

/// The themes that come with Atelier (`src/themes/builtin`): for each, its file (`theme.json`:
/// its name and its components) and the files of its color schemes (`schemes`: the colors of
/// the interface, of the code and of the terminal), in the order of [`builtin`]. A scheme may
/// start from one before it in its theme (`"base"`); one without a base gives every color.
/// First, the folder of the theme: its icons, when it has its own, are in a folder of it
/// (`"icons": "icons"`), which `build.rs` puts among the icons of the IDE.
const BUILTIN_FILES: [(&str, &str, &[&str]); 3] = [
    (
        "islands",
        include_str!("themes/builtin/islands/theme.json"),
        &[
            include_str!("themes/builtin/islands/schemes/dark.json"),
            include_str!("themes/builtin/islands/schemes/classic-dark.json"),
            include_str!("themes/builtin/islands/schemes/light.json"),
            include_str!("themes/builtin/islands/schemes/dark-high-contrast.json"),
            include_str!("themes/builtin/islands/schemes/light-high-contrast.json"),
            include_str!("themes/builtin/islands/schemes/dracula.json"),
            include_str!("themes/builtin/islands/schemes/monokai.json"),
            include_str!("themes/builtin/islands/schemes/nord.json"),
            include_str!("themes/builtin/islands/schemes/one-dark.json"),
            include_str!("themes/builtin/islands/schemes/solarized-dark.json"),
            include_str!("themes/builtin/islands/schemes/solarized-light.json"),
            include_str!("themes/builtin/islands/schemes/github-light.json"),
        ],
    ),
    (
        "material",
        include_str!("themes/builtin/material/theme.json"),
        &[
            include_str!("themes/builtin/material/schemes/dark.json"),
            include_str!("themes/builtin/material/schemes/light.json"),
            include_str!("themes/builtin/material/schemes/dark-high-contrast.json"),
            include_str!("themes/builtin/material/schemes/light-high-contrast.json"),
            include_str!("themes/builtin/material/schemes/dracula.json"),
            include_str!("themes/builtin/material/schemes/monokai.json"),
            include_str!("themes/builtin/material/schemes/nord.json"),
            include_str!("themes/builtin/material/schemes/one-dark.json"),
            include_str!("themes/builtin/material/schemes/solarized-dark.json"),
            include_str!("themes/builtin/material/schemes/solarized-light.json"),
            include_str!("themes/builtin/material/schemes/github-light.json"),
        ],
    ),
    (
        "cuboid",
        include_str!("themes/builtin/cuboid/theme.json"),
        &[
            include_str!("themes/builtin/cuboid/schemes/dark.json"),
            include_str!("themes/builtin/cuboid/schemes/light.json"),
            include_str!("themes/builtin/cuboid/schemes/dark-high-contrast.json"),
            include_str!("themes/builtin/cuboid/schemes/light-high-contrast.json"),
            include_str!("themes/builtin/cuboid/schemes/dracula.json"),
            include_str!("themes/builtin/cuboid/schemes/monokai.json"),
            include_str!("themes/builtin/cuboid/schemes/nord.json"),
            include_str!("themes/builtin/cuboid/schemes/one-dark.json"),
            include_str!("themes/builtin/cuboid/schemes/solarized-dark.json"),
            include_str!("themes/builtin/cuboid/schemes/solarized-light.json"),
            include_str!("themes/builtin/cuboid/schemes/github-light.json"),
        ],
    ),
];

/// What a theme of Atelier without a base starts from: no color at all.
const BLANK: Theme = {
    let none = Color32::PLACEHOLDER;
    Theme {
        dark: true,
        frame: none,
        island: none,
        popup: none,
        border: none,
        separator: none,
        hover: none,
        pressed: none,
        selection: none,
        selection_inactive: none,
        tool_open: none,
        accent: none,
        accent_hover: none,
        text: none,
        text_secondary: none,
        text_disabled: none,
        link: none,
        line_number: none,
        line_number_current: none,
        caret_row: none,
        execution_row: none,
        text_selection: none,
        field: none,
        modified: none,
        added: none,
        deleted: none,
        unversioned: none,
        conflict: none,
        diff_inserted: none,
        diff_deleted: none,
        diff_modified: none,
        diff_empty: none,
        success: none,
        warning: none,
        error: none,
        syntax: Syntax {
            text: none,
            keyword: none,
            string: none,
            number: none,
            comment: none,
            doc: none,
            function: none,
            constant: none,
            annotation: none,
            tag: none,
            attribute: none,
            key: none,
            escape: none,
        },
        terminal: [none; 16],
        components: Components::UNSET,
        font: "",
        code_font: "",
        icons: "",
    }
};

/// What [`BUILTIN_FILES`] give: each theme of Atelier in each of its color schemes, by name
/// (`Islands Dark`), and the theme and the scheme of each (`Islands`, `Dark`).
struct Builtin {
    themes: Vec<(String, Theme)>,
    labels: Vec<(String, String)>,
    /// The icons of each theme (`Material`), as [`Theme::icons`] names them.
    icons: Vec<(String, &'static str)>,
}

fn loaded() -> &'static Builtin {
    static BUILTIN: OnceLock<Builtin> = OnceLock::new();
    BUILTIN.get_or_init(|| {
        let mut themes = Vec::new();
        let mut labels = Vec::new();
        let mut icons = Vec::new();
        for (folder, file, schemes) in BUILTIN_FILES {
            let json: Value = serde_json::from_str(file).expect("a theme of Atelier");
            let family = json["name"].as_str().unwrap_or_default().to_string();
            assert!(!family.is_empty(), "a theme of Atelier has no name");
            let mut warnings = Vec::new();
            let mut shape = BLANK;
            read_components(json.get("components"), &mut shape.components, &mut warnings);
            read_look(&json, &mut shape, &mut warnings, |icons| {
                let set = format!("theme/{folder}/{icons}");
                crate::icon_set::has_theme_icons(&set).then_some(set)
            });
            assert!(warnings.is_empty(), "{family}: {}", warnings.join(", "));
            for (font, fonts) in [
                (shape.font, &crate::ui::INTERFACE_FONTS[..]),
                (shape.code_font, &crate::ui::CODE_FONTS[..]),
            ] {
                assert!(
                    font.is_empty() || fonts.contains(&font),
                    "{family}: {font} is not a font of Atelier"
                );
            }
            icons.push((family.clone(), shape.icons));
            // The schemes of the theme read so far, by their own name: what `base` names.
            let mut done: Vec<(String, Theme)> = Vec::new();
            for text in schemes {
                let parsed = parse_with(text, "", &done, |_| None, |dark| Theme { dark, ..shape })
                    .unwrap_or_else(|error| panic!("a color scheme of {family}: {error}"));
                assert!(!parsed.name.is_empty(), "a scheme of {family} has no name");
                let name = format!("{family} {}", parsed.name);
                assert!(
                    parsed.warnings.is_empty(),
                    "{name}: {}",
                    parsed.warnings.join(", ")
                );
                let theme = parsed.theme;
                let colors = (theme.values().into_iter())
                    .chain(theme.syntax.values())
                    .chain(TERMINAL_KEYS.into_iter().zip(theme.terminal));
                for (key, color) in colors {
                    assert!(color != Color32::PLACEHOLDER, "{name} lacks {key}");
                }
                for (component, props) in theme.components.values() {
                    for (prop, _, set) in props {
                        assert!(set, "{name} lacks components.{component}.{prop}");
                    }
                }
                done.push((parsed.name.clone(), theme));
                themes.push((name, theme));
                labels.push((family.clone(), parsed.name));
            }
        }
        Builtin {
            themes,
            labels,
            icons,
        }
    })
}

/// The themes that come with Atelier in each of their color schemes, by name (`Islands Dark`).
/// Their place in the list is what `settings.json` keeps in `theme`, and the first three are
/// the ones an older Atelier knows.
pub fn builtin() -> &'static [(String, Theme)] {
    &loaded().themes
}

/// The place in [`builtin`] of the theme a dark or a light interface starts from: the first
/// one of that kind.
pub fn default_index(dark: bool) -> usize {
    builtin()
        .iter()
        .position(|(_, theme)| theme.dark == dark)
        .unwrap_or(0)
}

/// The theme named `name` among `themes`.
fn named(themes: &[(String, Theme)], name: &str) -> Option<Theme> {
    themes
        .iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(name))
        .map(|(_, theme)| *theme)
}

/// `#RGB`, `#RRGGBB` or `#RRGGBBAA`.
pub fn parse_color(text: &str) -> Option<Color32> {
    let digits = text.trim().strip_prefix('#')?;
    if !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&digits[at..at + 2], 16).ok();
    match digits.len() {
        3 => {
            let nibble = |at: usize| {
                u8::from_str_radix(&digits[at..=at], 16)
                    .ok()
                    .map(|n| n * 17)
            };
            Some(Color32::from_rgb(nibble(0)?, nibble(1)?, nibble(2)?))
        }
        6 => Some(Color32::from_rgb(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(Color32::from_rgba_unmultiplied(
            byte(0)?,
            byte(2)?,
            byte(4)?,
            byte(6)?,
        )),
        _ => None,
    }
}

/// `#RRGGBB`, or `#RRGGBBAA` when the color is not opaque.
pub fn format_color(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// A theme read from a file, and what the file says that could not be used.
#[derive(Debug)]
pub struct Parsed {
    pub name: String,
    pub theme: Theme,
    pub warnings: Vec<String>,
}

/// Gives the colors of a section of a theme file to `set`, which says whether it knows the
/// key and keeps the color when there is one.
fn read_section(
    section: Option<&Value>,
    title: &str,
    warnings: &mut Vec<String>,
    mut set: impl FnMut(&str, Option<Color32>) -> bool,
) {
    let Some(section) = section else { return };
    let Some(colors) = section.as_object() else {
        warnings.push(trf!("theme.not_an_object", key = title));
        return;
    };
    for (key, value) in colors {
        let name = format!("{title}.{key}");
        let color = value.as_str().and_then(parse_color);
        if !set(key, color) {
            warnings.push(trf!("theme.unknown_key", key = name));
        } else if color.is_none() {
            warnings.push(trf!("theme.invalid_color", key = name, value = value));
        }
    }
}

/// Puts `color` in `slot`, when both are there. Returns whether the slot is.
fn put(slot: Option<&mut Color32>, color: Option<Color32>) -> bool {
    let known = slot.is_some();
    if let (Some(slot), Some(color)) = (slot, color) {
        *slot = color;
    }
    known
}

/// Gives to `components` the properties the `components` section of a theme file sets:
/// `{"button": {"radius": 8, "background": "accent"}}`.
fn read_components(
    section: Option<&Value>,
    components: &mut Components,
    warnings: &mut Vec<String>,
) {
    let Some(section) = section else { return };
    let Some(section) = section.as_object() else {
        warnings.push(trf!("theme.not_an_object", key = "components"));
        return;
    };
    for (component, props) in section {
        let Some(props) = props.as_object() else {
            let key = format!("components.{component}");
            warnings.push(trf!("theme.not_an_object", key = key));
            continue;
        };
        for (prop, value) in props {
            let key = format!("components.{component}.{prop}");
            match components.set(component, prop, value) {
                Set::Done => {}
                Set::Invalid => {
                    warnings.push(trf!("theme.invalid_value", key = key, value = value));
                }
                Set::Unknown => warnings.push(trf!("theme.unknown_key", key = key)),
            }
        }
    }
}

/// Gives to `theme` the fonts and the icons a theme file names (`fonts`, `icons`). `icons_at`
/// gives the icons of a folder next to the file, as [`Theme::icons`] names them, when the
/// folder is there.
fn read_look(
    root: &Value,
    theme: &mut Theme,
    warnings: &mut Vec<String>,
    icons_at: impl Fn(&str) -> Option<String>,
) {
    match root.get("fonts") {
        None => {}
        Some(Value::Object(fonts)) => {
            for (key, value) in fonts {
                let name = format!("fonts.{key}");
                let slot = match key.as_str() {
                    "interface" => &mut theme.font,
                    "code" => &mut theme.code_font,
                    _ => {
                        warnings.push(trf!("theme.unknown_key", key = name));
                        continue;
                    }
                };
                match value.as_str() {
                    Some(family) => *slot = intern(family.trim()),
                    None => warnings.push(trf!("theme.invalid_font", key = name, value = value)),
                }
            }
        }
        Some(_) => warnings.push(trf!("theme.not_an_object", key = "fonts")),
    }
    let Some(icons) = root.get("icons") else {
        return;
    };
    // A folder of the folder of the theme, and nothing that leads out of it.
    let folder = icons.as_str().map(str::trim).filter(|folder| {
        Path::new(folder)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            && !folder.contains(':')
    });
    match folder {
        None => warnings.push(trf!("theme.invalid_icons", value = icons)),
        Some("") => theme.icons = "",
        Some(folder) => match icons_at(folder) {
            Some(set) => theme.icons = intern(&set),
            None => warnings.push(trf!("theme.no_icons", folder = folder)),
        },
    }
}

/// The icons of the theme of Atelier named `name` (`Material`).
fn builtin_icons(name: &str) -> Option<&'static str> {
    (loaded().icons.iter())
        .find(|(family, _)| family.eq_ignore_ascii_case(name))
        .map(|(_, icons)| *icons)
}

/// Reads a theme file of the user, of the folder of the themes. `fallback_name` names a theme
/// that does not name itself (its file).
#[cfg(test)]
pub fn parse(text: &str, fallback_name: &str) -> Result<Parsed, String> {
    parse_in(text, fallback_name, &dir())
}

/// Reads a theme file of the user, of the folder `dir`: its icons are in a folder of it.
pub fn parse_in(text: &str, fallback_name: &str, dir: &Path) -> Result<Parsed, String> {
    let themes = builtin();
    let icons_at = |folder: &str| {
        builtin_icons(folder).map(str::to_string).or_else(|| {
            let folder = dir.join(folder);
            folder
                .is_dir()
                .then(|| folder.display().to_string().replace('\\', "/"))
        })
    };
    parse_with(text, fallback_name, themes, icons_at, |dark| {
        themes[default_index(dark)].1
    })
}

/// Reads a theme file. Its base is one of `bases`; without one it starts from `blank`, dark
/// or light.
fn parse_with(
    text: &str,
    fallback_name: &str,
    bases: &[(String, Theme)],
    icons_at: impl Fn(&str) -> Option<String>,
    blank: impl Fn(bool) -> Theme,
) -> Result<Parsed, String> {
    let json: Value = serde_json::from_str(text).map_err(|e| trf!("theme.invalid_json", e = e))?;
    let Some(root) = json.as_object() else {
        return Err(tr!("theme.not_a_theme").to_string());
    };
    let mut warnings = Vec::new();
    let mut theme = match root.get("base").and_then(Value::as_str) {
        Some(base) => named(bases, base).ok_or_else(|| trf!("theme.unknown_base", name = base))?,
        None => blank(root.get("dark").and_then(Value::as_bool).unwrap_or(true)),
    };
    if let Some(dark) = root.get("dark").and_then(Value::as_bool) {
        theme.dark = dark;
    }
    for key in root.keys() {
        if ![
            "name",
            "base",
            "dark",
            "colors",
            "syntax",
            "terminal",
            "components",
            "fonts",
            "icons",
        ]
        .contains(&key.as_str())
        {
            warnings.push(trf!("theme.unknown_key", key = key));
        }
    }
    read_components(root.get("components"), &mut theme.components, &mut warnings);
    read_look(&json, &mut theme, &mut warnings, icons_at);
    read_section(root.get("colors"), "colors", &mut warnings, |key, color| {
        put(theme.slot(key), color)
    });
    read_section(root.get("syntax"), "syntax", &mut warnings, |key, color| {
        put(theme.syntax.slot(key), color)
    });
    read_section(
        root.get("terminal"),
        "terminal",
        &mut warnings,
        |key, color| {
            let index = TERMINAL_KEYS.iter().position(|k| *k == key);
            put(index.map(|i| &mut theme.terminal[i]), color)
        },
    );
    let name = root
        .get("name")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or(fallback_name)
        .to_string();
    Ok(Parsed {
        name,
        theme,
        warnings,
    })
}

/// The text of a theme file with every color of `theme`, the look of its components, its
/// fonts and its icons, to start a new theme from.
pub fn to_json(name: &str, theme: &Theme) -> String {
    let section = |values: Vec<(&'static str, Color32)>| -> Value {
        Value::Object(
            values
                .into_iter()
                .map(|(key, color)| (key.to_string(), Value::String(format_color(color))))
                .collect::<Map<_, _>>(),
        )
    };
    let mut root = Map::new();
    root.insert("name".into(), Value::String(name.into()));
    root.insert(
        "base".into(),
        Value::String(builtin()[default_index(theme.dark)].0.clone()),
    );
    root.insert("dark".into(), Value::Bool(theme.dark));
    root.insert("colors".into(), section(theme.values()));
    root.insert("syntax".into(), section(theme.syntax.values()));
    root.insert(
        "terminal".into(),
        section(TERMINAL_KEYS.into_iter().zip(theme.terminal).collect()),
    );
    let components: Map<String, Value> = (theme.components.values().into_iter())
        .map(|(component, props)| {
            let props: Map<String, Value> = props
                .into_iter()
                .map(|(prop, value, _)| (prop.to_string(), value))
                .collect();
            (component.to_string(), Value::Object(props))
        })
        .collect();
    root.insert("components".into(), Value::Object(components));
    let mut fonts = Map::new();
    fonts.insert("interface".into(), Value::String(theme.font.into()));
    fonts.insert("code".into(), Value::String(theme.code_font.into()));
    root.insert("fonts".into(), Value::Object(fonts));
    // The icons of a theme of Atelier by the name of that theme, a folder of the folder of the
    // themes by its name there.
    let icons = (loaded().icons.iter())
        .find(|(_, icons)| !icons.is_empty() && *icons == theme.icons)
        .map(|(family, _)| family.clone())
        .or_else(|| {
            let dir = dir().display().to_string().replace('\\', "/");
            let folder = theme.icons.strip_prefix(&dir)?.trim_start_matches('/');
            Some(folder.to_string())
        })
        .unwrap_or_default();
    root.insert("icons".into(), Value::String(icons));
    let mut text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
    text.push('\n');
    text
}

/// The folder of the themes of the user.
pub fn dir() -> PathBuf {
    crate::cli::data_dir().join("themes")
}

/// The theme files of a folder, by name.
fn files(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("json"))
        })
        .collect();
    files.sort();
    files
}

/// The files of the folders of a folder, whatever their depth: the icons of the themes.
fn icon_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut pending: Vec<PathBuf> = (fs::read_dir(dir).into_iter().flatten().flatten())
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// What tells that the theme files of a folder changed, or the icons in its folders: their
/// names, dates and sizes.
type Stamp = Vec<(PathBuf, Option<SystemTime>, u64)>;

fn stamp(dir: &Path) -> Stamp {
    files(dir)
        .into_iter()
        .chain(icon_files(dir))
        .map(|path| {
            let meta = fs::metadata(&path).ok();
            let modified = meta.as_ref().and_then(|m| m.modified().ok());
            let len = meta.map_or(0, |m| m.len());
            (path, modified, len)
        })
        .collect()
}

/// A theme the user can pick.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub name: String,
    pub theme: Theme,
    /// The file of a theme of the user; none for the themes of Atelier.
    pub file: Option<PathBuf>,
    /// The theme it is a color scheme of (`Islands`), and that scheme (`Dark`). A theme of
    /// the user is its own group, without a scheme.
    pub group: String,
    pub scheme: String,
}

/// The theme the user wants.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The theme, unless the interface follows the system.
    pub name: String,
    /// Light or dark as the system is, with the two themes below.
    pub follow_system: bool,
    pub light: String,
    pub dark: String,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            name: builtin()[0].0.clone(),
            follow_system: false,
            light: builtin()[default_index(false)].0.clone(),
            dark: builtin()[default_index(true)].0.clone(),
        }
    }
}

/// The themes of Atelier, then the ones of the user.
#[derive(Clone, Debug)]
pub struct Themes {
    pub list: Vec<Entry>,
    /// The files that are not a theme, or only in part, and why.
    pub problems: Vec<(PathBuf, String)>,
    stamp: Stamp,
}

impl Default for Themes {
    fn default() -> Self {
        Self::builtin()
    }
}

impl Themes {
    /// The themes of Atelier only.
    pub fn builtin() -> Self {
        Self {
            list: builtin()
                .iter()
                .zip(&loaded().labels)
                .map(|((name, theme), (group, scheme))| Entry {
                    name: name.clone(),
                    theme: *theme,
                    file: None,
                    group: group.clone(),
                    scheme: scheme.clone(),
                })
                .collect(),
            problems: Vec::new(),
            stamp: Vec::new(),
        }
    }

    /// The themes of Atelier and the ones of the files of `dir`.
    pub fn load(dir: &Path) -> Self {
        let mut themes = Self::builtin();
        themes.stamp = stamp(dir);
        for path in files(dir) {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let parsed = fs::read_to_string(&path)
                .map_err(|e| e.to_string())
                .and_then(|text| parse_in(&text, &stem, dir));
            match parsed {
                Ok(mut parsed) => {
                    // A font that is not there leaves the one of the settings.
                    for (key, font, fonts) in [
                        (
                            "fonts.interface",
                            &mut parsed.theme.font,
                            &crate::ui::INTERFACE_FONTS[..],
                        ),
                        (
                            "fonts.code",
                            &mut parsed.theme.code_font,
                            &crate::ui::CODE_FONTS[..],
                        ),
                    ] {
                        if !font.is_empty() && !crate::ui::has_font(font, fonts) {
                            let warning = trf!("theme.unknown_font", key = key, name = *font);
                            parsed.warnings.push(warning);
                            *font = "";
                        }
                    }
                    for warning in parsed.warnings {
                        themes.problems.push((path.clone(), warning));
                    }
                    if themes.index(&parsed.name).is_some() {
                        themes
                            .problems
                            .push((path, trf!("theme.duplicate_name", name = parsed.name)));
                    } else {
                        themes.list.push(Entry {
                            group: parsed.name.clone(),
                            scheme: String::new(),
                            name: parsed.name,
                            theme: parsed.theme,
                            file: Some(path),
                        });
                    }
                }
                Err(error) => themes.problems.push((path, error)),
            }
        }
        themes
    }

    /// Whether the files of `dir` changed since they were read.
    pub fn outdated(&self, dir: &Path) -> bool {
        stamp(dir) != self.stamp
    }

    fn index(&self, name: &str) -> Option<usize> {
        self.list
            .iter()
            .position(|entry| entry.name.eq_ignore_ascii_case(name))
    }

    pub fn entry(&self, name: &str) -> Option<&Entry> {
        self.index(name).map(|index| &self.list[index])
    }

    pub fn get(&self, name: &str) -> Option<Theme> {
        self.entry(name).map(|entry| entry.theme)
    }

    /// The name the theme `choice` asks for, the system being dark or light (dark when it does
    /// not say).
    pub fn wanted<'a>(&self, choice: &'a Choice, system_dark: Option<bool>) -> &'a str {
        if !choice.follow_system {
            &choice.name
        } else if system_dark.unwrap_or(true) {
            &choice.dark
        } else {
            &choice.light
        }
    }

    /// The theme `choice` asks for. A theme that is not there anymore (its file was removed)
    /// gives the default one, dark or light as the system is.
    pub fn resolve(&self, choice: &Choice, system_dark: Option<bool>) -> Theme {
        self.get(self.wanted(choice, system_dark))
            .unwrap_or_else(|| builtin()[default_index(system_dark.unwrap_or(true))].1)
    }

    /// The themes the user picks among, in order: those of Atelier (`Islands`), then each
    /// theme of the user.
    pub fn groups(&self) -> Vec<&str> {
        let mut groups: Vec<&str> = Vec::new();
        for entry in &self.list {
            if !groups.contains(&entry.group.as_str()) {
                groups.push(&entry.group);
            }
        }
        groups
    }

    /// The name of the theme `group` in the color scheme closest to the one of `current`:
    /// the same scheme, or one as dark or as light, or its first one.
    pub fn in_group(&self, group: &str, current: &str) -> Option<&str> {
        let current = self.entry(current);
        let of_group = || self.list.iter().filter(|entry| entry.group == group);
        let same = of_group().find(|e| current.is_some_and(|c| c.scheme == e.scheme));
        let alike = || of_group().find(|e| current.is_some_and(|c| c.theme.dark == e.theme.dark));
        same.or_else(alike)
            .or_else(|| of_group().next())
            .map(|entry| entry.name.as_str())
    }

    /// A name no theme has yet: `wanted`, or `wanted 2`, `wanted 3`…
    pub fn free_name(&self, wanted: &str) -> String {
        (1..)
            .map(|n| {
                if n == 1 {
                    wanted.to_string()
                } else {
                    format!("{wanted} {n}")
                }
            })
            .find(|name| self.index(name).is_none())
            .expect("a free name")
    }
}

/// The name of the file of a theme: its name in lowercase, without what a file name cannot hold.
fn file_stem(name: &str) -> String {
    let stem: String = name
        .trim()
        .chars()
        .map(|c| {
            if c.is_alphanumeric() {
                c.to_lowercase().next().unwrap_or(c)
            } else {
                '-'
            }
        })
        .collect();
    let stem = stem
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if stem.is_empty() {
        "theme".into()
    } else {
        stem
    }
}

/// Writes in `dir` the file of a new theme named `name` with the colors of `theme`, without
/// replacing a file that is there. Returns the file.
pub fn create(dir: &Path, name: &str, theme: &Theme) -> std::io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let stem = file_stem(name);
    let path = (1..)
        .map(|n| {
            if n == 1 {
                dir.join(format!("{stem}.json"))
            } else {
                dir.join(format!("{stem}-{n}.json"))
            }
        })
        .find(|path| !path.exists())
        .expect("a free file name");
    fs::write(&path, to_json(name, theme))?;
    Ok(path)
}

#[cfg(test)]
#[path = "../test/theme/tests.rs"]
mod tests;
