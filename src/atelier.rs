//! The `.atelier` folder of a project: what the IDE keeps in the project, apart from its files. It
//! has its own `.gitignore`: what is generated (sessions, the context graph) stays out of version
//! control, the way to version it being to remove its line there.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

pub fn dir(root: &Path) -> PathBuf {
    root.join(".atelier")
}

/// Makes sure `.atelier/.gitignore` lists `entry` (`graph/`), keeping the lines already there.
pub fn ensure_ignored(root: &Path, entry: &str) {
    let folder = dir(root);
    if fs::create_dir_all(&folder).is_err() {
        return;
    }
    let file = folder.join(".gitignore");
    let current = fs::read_to_string(&file).unwrap_or_default();
    if current.lines().any(|l| l.trim() == entry) {
        return;
    }
    let mut text = current;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(entry);
    text.push('\n');
    let _ = fs::write(file, text);
}

fn config_path(root: &Path) -> PathBuf {
    dir(root).join("config.json")
}

fn config(root: &Path) -> Value {
    fs::read(config_path(root))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

/// Whether the context graph is on for the project: None when the user was never asked (or
/// said "later"), Some(false) when they declined.
pub fn graph_setting(root: &Path) -> Option<bool> {
    config(root)["graph"]["enabled"].as_bool()
}

pub fn set_graph_setting(root: &Path, enabled: bool) {
    set_setting(root, "graph", json!({"enabled": enabled}));
}

/// The color of the project chosen by the user (`"color": "#3F7FE0"` in `.atelier/config.json`),
/// None while the IDE picks one from the name of the project.
pub fn color(root: &Path) -> Option<[u8; 3]> {
    parse_color(config(root)["color"].as_str()?)
}

/// `#RRGGBB`, the `#` being optional.
fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let byte = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some([byte(0)?, byte(2)?, byte(4)?])
}

/// Keeps the color of the project, or forgets it (None): the IDE picks one again.
pub fn set_color(root: &Path, color: Option<[u8; 3]>) {
    match color {
        Some([r, g, b]) => set_setting(root, "color", json!(format!("#{r:02X}{g:02X}{b:02X}"))),
        None => {
            let mut config = config(root);
            let removed = config.as_object_mut().and_then(|map| map.remove("color"));
            if removed.is_some() {
                write_config(root, &config);
            }
        }
    }
}

/// The files that can be the icon of a project, in its `.atelier` folder: the first one there.
pub const ICONS: [&str; 2] = ["icon.svg", "icon.png"];

/// The icon of the project, shown in place of its initials: `.atelier/icon.svg` or `icon.png`.
pub fn icon(root: &Path) -> Option<PathBuf> {
    let folder = dir(root);
    ICONS
        .iter()
        .map(|name| folder.join(name))
        .find(|file| file.is_file())
}

/// The pictures that can be chosen as the icon of a project.
pub const ICON_SOURCES: [&str; 6] = ["svg", "png", "jpg", "jpeg", "webp", "bmp"];
/// The side of the icon kept in the project, in pixels: enough for a badge on any screen.
const ICON_SIDE: u32 = 256;

/// Keeps a picture as the icon of the project, in place of the one it had; None removes the
/// icon. An SVG is copied as it is; another picture becomes `icon.png`, made smaller when it is
/// larger than [`ICON_SIDE`], its proportions kept.
pub fn set_icon(root: &Path, picture: Option<&Path>) -> anyhow::Result<()> {
    let folder = dir(root);
    // Read first: the picture can be the icon the project already has.
    let icon = match picture {
        Some(picture) => {
            let extension = picture.extension().unwrap_or_default().to_string_lossy();
            let extension = extension.to_lowercase();
            anyhow::ensure!(
                ICON_SOURCES.contains(&extension.as_str()),
                "the icon of a project is an SVG, PNG, JPEG, WebP or BMP picture"
            );
            let bytes = fs::read(picture)?;
            Some(if extension == "svg" {
                ("icon.svg", bytes)
            } else {
                ("icon.png", icon_png(&bytes)?)
            })
        }
        None => None,
    };
    for old in ICONS {
        let _ = fs::remove_file(folder.join(old));
    }
    if let Some((name, bytes)) = icon {
        fs::create_dir_all(&folder)?;
        fs::write(folder.join(name), bytes)?;
    }
    Ok(())
}

/// A picture as a PNG that fits in a square of [`ICON_SIDE`].
fn icon_png(bytes: &[u8]) -> anyhow::Result<Vec<u8>> {
    let mut picture = image::load_from_memory(bytes)?;
    if picture.width() > ICON_SIDE || picture.height() > ICON_SIDE {
        picture = picture.resize(ICON_SIDE, ICON_SIDE, image::imageops::FilterType::Lanczos3);
    }
    let mut png = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut png, image::ImageFormat::Png)?;
    Ok(png.into_inner())
}
/// The plugins that are on (`true`) and off (`false`) in the project, in the `plugins` section of
/// `.atelier/config.json`: the built-in ones by their id, the external ones by the id of their
/// manifest. A plugin it does not list has not been decided yet; `"auto"` leaves it to the IDE
/// (Git: on while the project has a `.git`).
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default)]
pub struct PluginStates {
    pub builtin: BTreeMap<String, PluginState>,
    pub external: BTreeMap<String, bool>,
}

/// The state of a built-in plugin in a project: `true`, `false` or `"auto"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(untagged)]
pub enum PluginState {
    /// Turned on or off for this project, in the Plugins window or by hand.
    Set(bool),
    /// Decided by the IDE, while nobody turns it on or off.
    Auto(Auto),
}

/// The word `"auto"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Auto {
    Auto,
}

impl PluginState {
    pub const AUTO: Self = Self::Auto(Auto::Auto);
}

pub fn plugin_states(root: &Path) -> PluginStates {
    serde_json::from_value(setting(root, "plugins")).unwrap_or_default()
}

pub fn set_plugin_states(root: &Path, states: &PluginStates) {
    if let Ok(value) = serde_json::to_value(states) {
        set_setting(root, "plugins", value);
    }
}

/// A section of `.atelier/config.json` (`runtimes`), `Null` when it is not there.
pub fn setting(root: &Path, key: &str) -> Value {
    config(root)[key].clone()
}

/// Replaces a section of `.atelier/config.json`, keeping the others.
pub fn set_setting(root: &Path, key: &str, value: Value) {
    let mut config = config(root);
    config[key] = value;
    write_config(root, &config);
}

fn write_config(root: &Path, config: &Value) {
    let _ = fs::create_dir_all(dir(root));
    if let Ok(json) = serde_json::to_vec_pretty(config) {
        let _ = fs::write(config_path(root), json);
    }
}

#[cfg(test)]
#[path = "../test/atelier/tests.rs"]
mod tests;
