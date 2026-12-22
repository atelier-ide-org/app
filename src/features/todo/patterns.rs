//! The patterns of the TODO comments, as in IntelliJ's Settings > Editor > TODO: regular
//! expressions looked for in the comments, each case sensitive or not. By default `\btodo\b.*`
//! and `\bfixme\b.*`, in any case. The user's are kept in `todo.json`, in the folder of the
//! settings of the IDE.

use regex::Regex;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pattern {
    pub regex: String,
    #[serde(default)]
    pub case_sensitive: bool,
}

impl Pattern {
    pub fn new(regex: &str, case_sensitive: bool) -> Self {
        Self {
            regex: regex.into(),
            case_sensitive,
        }
    }

    /// Why the regular expression is not valid, for Settings; None when it is.
    pub fn error(&self) -> Option<String> {
        match self.regex.trim() {
            "" => None,
            regex => Regex::new(regex).err().map(|e| e.to_string()),
        }
    }
}

/// IntelliJ's patterns.
pub fn defaults() -> Vec<Pattern> {
    vec![
        Pattern::new(r"\btodo\b.*", false),
        Pattern::new(r"\bfixme\b.*", false),
    ]
}

/// One expression for all the valid patterns, each with its own case; one that matches nothing
/// when there is none.
pub fn compile(patterns: &[Pattern]) -> Regex {
    let parts: Vec<String> = patterns
        .iter()
        .filter(|p| !p.regex.trim().is_empty() && p.error().is_none())
        .map(|p| match p.case_sensitive {
            true => format!("(?:{})", p.regex.trim()),
            false => format!("(?i:{})", p.regex.trim()),
        })
        .collect();
    let joined = match parts.is_empty() {
        true => r"[^\s\S]".to_string(),
        false => parts.join("|"),
    };
    Regex::new(&joined).unwrap_or_else(|_| Regex::new(r"[^\s\S]").expect("empty pattern"))
}

/// The patterns of a `todo.json`; the defaults when it cannot be read.
pub fn parse(text: &str) -> Vec<Pattern> {
    serde_json::from_str(text).unwrap_or_else(|_| defaults())
}

fn file() -> PathBuf {
    crate::cli::data_dir().join("todo.json")
}

/// The patterns of the user and the one regex they make.
type Compiled = (Arc<Vec<Pattern>>, Arc<Regex>);

static USER: RwLock<Option<Compiled>> = RwLock::new(None);
/// Counts the changes of the patterns: the TODO window reads the project again after one.
static GENERATION: AtomicU64 = AtomicU64::new(0);

fn current() -> Compiled {
    if let Some(current) = USER.read().ok().and_then(|g| g.clone()) {
        return current;
    }
    let list = match fs::read_to_string(file()) {
        Ok(text) => parse(&text),
        Err(_) => defaults(),
    };
    let current = (Arc::new(list.clone()), Arc::new(compile(&list)));
    if let Ok(mut guard) = USER.write() {
        *guard = Some(current.clone());
    }
    current
}

/// The patterns of the user, read once and again after `save`.
pub fn user() -> Arc<Vec<Pattern>> {
    current().0
}

/// The expression of the patterns of the user.
pub fn regex() -> Arc<Regex> {
    current().1
}

pub fn generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}

pub fn save(list: &[Pattern]) -> std::io::Result<()> {
    let path = file();
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    fs::write(&path, serde_json::to_string_pretty(list)?)?;
    if let Ok(mut guard) = USER.write() {
        *guard = None;
    }
    GENERATION.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

/// Settings > Editor > TODO: the list of the patterns, each with its case, an error under one
/// that is not valid, buttons to add one and to go back to IntelliJ's.
pub fn settings_page(ui: &mut eframe::egui::Ui, patterns: &mut Vec<Pattern>) {
    use eframe::egui::{self, RichText};
    let t = crate::ui::theme(ui.ctx());
    ui.add(
        egui::Label::new(
            RichText::new(tr!("todo.patterns_hint"))
                .small()
                .color(t.text_secondary),
        )
        .wrap(),
    );
    ui.add_space(6.0);
    ui.label(RichText::new(tr!("todo.patterns")).font(crate::ui::semibold(13.0)));
    ui.add_space(4.0);
    let mut remove = None;
    for (i, pattern) in patterns.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut pattern.regex)
                    .font(egui::TextStyle::Monospace)
                    .desired_width(320.0),
            );
            crate::ui::checkbox(ui, &mut pattern.case_sensitive, tr!("todo.case_sensitive"));
            if crate::ui::icon_button(ui, "closeSmall", tr!("todo.remove_pattern")).clicked() {
                remove = Some(i);
            }
        });
        if let Some(error) = pattern.error() {
            ui.label(RichText::new(error).small().color(t.error));
        }
    }
    if let Some(i) = remove {
        patterns.remove(i);
    }
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if crate::ui::button(ui, tr!("todo.add_pattern")).clicked() {
            patterns.push(Pattern::new("", false));
        }
        if crate::ui::button(ui, tr!("todo.reset_patterns")).clicked() {
            *patterns = defaults();
        }
    });
}

#[cfg(test)]
#[path = "../../../test/features/todo/patterns_tests.rs"]
mod tests;
