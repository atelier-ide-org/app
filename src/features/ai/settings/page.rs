//! Settings > Tools > AI Assistant: the master switch, what is sent, the providers (name,
//! address, key, test of the connection and the models to offer), and the provider and model of
//! each use, with the options of the inline completion.

use super::{Choice, Draft, models_for};
use crate::features::ai::{ProviderConfig, ProviderKind, Use, keys};
use eframe::egui::{self, RichText, Sense, vec2};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};

const LABEL_WIDTH: f32 = 130.0;
const FIELD_WIDTH: f32 = 340.0;

/// The test of the connection of a provider: running, or the models it gave or its error.
#[derive(Clone, Debug)]
enum Fetch {
    Running,
    Done(Result<Vec<String>, String>),
}

/// The tests of the connection, by provider id; they outlive the dialog, like a cache of the
/// lists of models.
static FETCHES: LazyLock<Mutex<HashMap<String, Fetch>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn fetch(id: &str) -> Option<Fetch> {
    FETCHES.lock().ok().and_then(|f| f.get(id).cloned())
}

/// Asks the provider its models on a thread, with the key typed or else the saved one.
fn test_connection(ctx: &egui::Context, config: ProviderConfig, key: Option<String>) {
    if let Ok(mut fetches) = FETCHES.lock() {
        fetches.insert(config.id.clone(), Fetch::Running);
    }
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        let result = crate::features::ai::provider(&config, key).models();
        if let Ok(mut fetches) = FETCHES.lock() {
            fetches.insert(config.id.clone(), Fetch::Done(result));
        }
        ctx.request_repaint();
    });
}

/// The key a provider would use with what the page holds: the key typed (an empty one removes
/// the saved key), else the saved one, else the environment variable of its kind.
fn key_for(draft: &Draft, config: &ProviderConfig) -> Option<String> {
    let stored = match draft.keys.0.get(&config.id) {
        Some(typed) => Some(typed.clone()),
        None => keys::stored(&config.id),
    };
    keys::resolve(Some(config.kind), stored, &keys::env)
}

/// A line of the form: the label in a column, then the control.
fn row<R>(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.horizontal(|ui| {
        ui.set_min_height(28.0);
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL_WIDTH, 22.0), Sense::hover());
        let t = crate::ui::theme(ui.ctx());
        crate::ui::paint_text(
            ui,
            rect,
            rect.left(),
            label,
            t.text,
            egui::FontId::proportional(13.0),
        );
        add(ui)
    })
    .inner
}

fn title(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(RichText::new(text).font(crate::ui::semibold(13.0)));
    ui.separator();
}

fn note(ui: &mut egui::Ui, text: &str) {
    let t = crate::ui::theme(ui.ctx());
    ui.add(egui::Label::new(RichText::new(text).small().color(t.text_secondary)).wrap());
}

/// The page, on the draft of the settings.
pub fn show(ui: &mut egui::Ui, draft: &mut Draft) {
    crate::ui::checkbox(ui, &mut draft.settings.enabled, tr!("ai.enabled"));
    if draft.settings.enabled && draft.settings.providers.is_empty() {
        note(ui, tr!("ai.add_provider_first"));
    }
    ui.add_space(4.0);
    note(ui, tr!("ai.privacy"));

    title(ui, tr!("ai.providers"));
    let mut remove = None;
    for index in 0..draft.settings.providers.len() {
        if provider_section(ui, draft, index) {
            remove = Some(index);
        }
        ui.add_space(6.0);
    }
    if let Some(index) = remove {
        let id = draft.settings.providers[index].id.clone();
        draft.settings.remove(&id);
        // Its saved key goes with it on Apply; a provider added again under its id starts
        // without it.
        draft.keys.0.insert(id, String::new());
    }
    let mut added = None;
    egui::ComboBox::from_id_salt("ai_add_provider")
        .selected_text(tr!("ai.add_provider"))
        .width(220.0)
        .show_ui(ui, |ui| {
            for kind in ProviderKind::ALL {
                if ui.selectable_label(false, kind.label()).clicked() {
                    added = Some(kind);
                }
            }
        });
    if let Some(kind) = added {
        let id = draft.settings.add(kind);
        draft.keys.0.remove(&id);
    }

    title(ui, tr!("ai.uses"));
    uses(ui, draft);
    ui.add_space(8.0);
    crate::ui::checkbox(
        ui,
        &mut draft.settings.inline_completion,
        tr!("ai.inline_completion"),
    );
    ui.add_enabled_ui(draft.settings.inline_completion, |ui| {
        row(ui, tr!("ai.delay"), |ui| {
            ui.add(
                egui::DragValue::new(&mut draft.settings.completion_delay_ms)
                    .range(50..=3000)
                    .speed(10.0)
                    .suffix(" ms"),
            );
        });
    });
}

/// The section of a provider. Returns whether its Remove button was clicked.
fn provider_section(ui: &mut egui::Ui, draft: &mut Draft, index: usize) -> bool {
    let t = crate::ui::theme(ui.ctx());
    let mut removed = false;
    let config = draft.settings.providers[index].clone();
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(RichText::new(&config.name).font(crate::ui::semibold(13.0)));
            ui.label(RichText::new(config.kind.label()).color(t.text_secondary));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                removed = crate::ui::button(ui, tr!("ai.remove")).clicked();
            });
        });
        let provider = &mut draft.settings.providers[index];
        row(ui, tr!("ai.name"), |ui| {
            ui.add(egui::TextEdit::singleline(&mut provider.name).desired_width(FIELD_WIDTH));
        });
        row(ui, tr!("ai.base_url"), |ui| {
            let mut url = provider.base_url.clone().unwrap_or_default();
            let edit = egui::TextEdit::singleline(&mut url)
                .hint_text(provider.kind.default_base_url())
                .desired_width(FIELD_WIDTH);
            if ui.add(edit).changed() {
                provider.base_url = Some(url).filter(|u| !u.trim().is_empty());
            }
        });
        if config.kind.takes_key() {
            key_row(ui, draft, &config);
        } else {
            note(ui, tr!("ai.local_no_key"));
        }
        ui.horizontal(|ui| {
            ui.add_space(LABEL_WIDTH + ui.spacing().item_spacing.x);
            let running = matches!(fetch(&config.id), Some(Fetch::Running));
            let clicked = ui
                .add_enabled_ui(!running, |ui| {
                    crate::ui::button(ui, tr!("ai.test_connection"))
                })
                .inner
                .clicked();
            if clicked {
                let current = draft.settings.providers[index].clone();
                let key = key_for(draft, &current);
                test_connection(ui.ctx(), current, key);
            }
            match fetch(&config.id) {
                Some(Fetch::Running) => {
                    ui.spinner();
                }
                Some(Fetch::Done(Ok(models))) => {
                    ui.label(
                        RichText::new(trf!("ai.connected", count = models.len())).color(t.success),
                    );
                }
                Some(Fetch::Done(Err(error))) => {
                    ui.add(egui::Label::new(RichText::new(error).color(t.error)).wrap());
                }
                None => {}
            }
        });
        models(ui, &mut draft.settings.providers[index]);
    });
    removed
}

/// The API key: a password field over the key typed; the saved key is never shown.
fn key_row(ui: &mut egui::Ui, draft: &mut Draft, config: &ProviderConfig) {
    let typed = draft.keys.0.get(&config.id).cloned();
    let saved = typed.is_none() && keys::stored(&config.id).is_some();
    let env = config
        .kind
        .env_var()
        .filter(|name| keys::env(name).is_some_and(|v| !v.trim().is_empty()));
    let hint = match (saved, typed.as_deref(), env) {
        (true, _, _) => tr!("ai.key_saved"),
        (false, Some(""), _) | (false, None, None) if config.kind.needs_key() => {
            tr!("ai.key_none")
        }
        (false, _, Some(_)) => tr!("ai.key_from_env"),
        _ => tr!("ai.key_optional"),
    };
    row(ui, tr!("ai.api_key"), |ui| {
        let mut text = typed.clone().unwrap_or_default();
        let edit = egui::TextEdit::singleline(&mut text)
            .password(true)
            .hint_text(hint)
            .desired_width(FIELD_WIDTH);
        if ui.add(edit).changed() {
            draft.keys.0.insert(config.id.clone(), text);
        }
        if (saved || typed.as_deref().is_some_and(|k| !k.is_empty()))
            && ui.link(tr!("ai.forget_key")).clicked()
        {
            draft.keys.0.insert(config.id.clone(), String::new());
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(LABEL_WIDTH + ui.spacing().item_spacing.x);
        let text = match env {
            Some(name) => trf!("ai.key_store_env", name = name),
            None => tr!("ai.key_store").to_string(),
        };
        note(ui, &text);
    });
}

/// The models to offer in the choosers: the fetched ones (or the suggested ones) to tick, and
/// one to add by its id.
fn models(ui: &mut egui::Ui, provider: &mut ProviderConfig) {
    let mut all: Vec<String> = match fetch(&provider.id) {
        Some(Fetch::Done(Ok(models))) if !models.is_empty() => models,
        _ => provider
            .kind
            .suggested_models()
            .iter()
            .map(|m| m.to_string())
            .collect(),
    };
    for model in &provider.models {
        if !all.contains(model) {
            all.push(model.clone());
        }
    }
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(LABEL_WIDTH, 22.0), Sense::hover());
        let t = crate::ui::theme(ui.ctx());
        crate::ui::paint_text(
            ui,
            rect,
            rect.left(),
            tr!("ai.models"),
            t.text,
            egui::FontId::proportional(13.0),
        );
        ui.vertical(|ui| {
            egui::ScrollArea::vertical()
                .id_salt(("ai_models", &provider.id))
                .max_height(150.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for model in &all {
                        let mut ticked = provider.models.contains(model);
                        if crate::ui::checkbox(ui, &mut ticked, model).clicked() {
                            match ticked {
                                true => provider.models.push(model.clone()),
                                false => provider.models.retain(|m| m != model),
                            }
                        }
                    }
                });
            let id = ui.make_persistent_id(("ai_new_model", &provider.id));
            let mut typed: String = ui.data_mut(|d| d.get_temp(id)).unwrap_or_default();
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut typed)
                        .hint_text(tr!("ai.model_id"))
                        .desired_width(220.0),
                );
                let model = typed.trim().to_string();
                if ui
                    .add_enabled_ui(!model.is_empty(), |ui| {
                        crate::ui::button(ui, tr!("ai.add_model"))
                    })
                    .inner
                    .clicked()
                {
                    if !provider.models.contains(&model) {
                        provider.models.push(model);
                    }
                    typed.clear();
                }
            });
            ui.data_mut(|d| d.insert_temp(id, typed));
            note(ui, tr!("ai.models_hint"));
        });
    });
}

/// The provider and model of each use.
fn uses(ui: &mut egui::Ui, draft: &mut Draft) {
    let settings = &mut draft.settings;
    let providers = settings.providers.clone();
    egui::Grid::new("ai_uses")
        .num_columns(3)
        .spacing([12.0, 8.0])
        .show(ui, |ui| {
            for what in Use::ALL {
                ui.label(what.label());
                let choice = settings.choice_mut(what);
                let current = choice
                    .as_ref()
                    .and_then(|c| providers.iter().find(|p| p.id == c.provider));
                let fallback = match what {
                    Use::Chat => tr!("ai.none"),
                    _ => tr!("ai.same_as_chat"),
                };
                let mut picked: Option<Option<String>> = None;
                egui::ComboBox::from_id_salt(("ai_use_provider", what))
                    .width(200.0)
                    .selected_text(current.map_or(fallback, |p| p.name.as_str()))
                    .show_ui(ui, |ui| {
                        if ui.selectable_label(current.is_none(), fallback).clicked() {
                            picked = Some(None);
                        }
                        for provider in &providers {
                            let selected = current.is_some_and(|c| c.id == provider.id);
                            if ui.selectable_label(selected, &provider.name).clicked() {
                                picked = Some(Some(provider.id.clone()));
                            }
                        }
                    });
                let current = current.cloned();
                if let Some(picked) = picked {
                    *choice = picked.map(|provider| Choice {
                        provider,
                        model: String::new(),
                    });
                }
                match (current, choice.as_mut()) {
                    (Some(config), Some(choice)) if choice.provider == config.id => {
                        model_combo(ui, what, &config, choice);
                    }
                    _ => {
                        ui.label("");
                    }
                }
                ui.end_row();
            }
        });
}

fn model_combo(ui: &mut egui::Ui, what: Use, config: &ProviderConfig, choice: &mut Choice) {
    let default = config.kind.default_model(what);
    let default_text = match default {
        "" => tr!("ai.pick_model").to_string(),
        model => trf!("ai.default_model", model = model),
    };
    let mut models = models_for(config);
    if !choice.model.is_empty() && !models.contains(&choice.model) {
        models.push(choice.model.clone());
    }
    let selected = match choice.model.as_str() {
        "" => default_text.clone(),
        model => model.to_string(),
    };
    egui::ComboBox::from_id_salt(("ai_use_model", what))
        .width(240.0)
        .selected_text(selected)
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut choice.model, String::new(), default_text);
            for model in models {
                let text = model.clone();
                ui.selectable_value(&mut choice.model, model, text);
            }
        });
}
