//! The schema of the JSON or YAML file of the editor, in the status bar as IntelliJ shows it; a
//! click chooses another one for the file: the automatic one, none, or one of SchemaStore.

use crate::languages::json::store::{self, Choice};
use crate::ui;
use eframe::egui::{self, Popup};
use std::path::Path;

/// Schemas listed at most: the filter finds the others.
const SHOWN: usize = 200;

/// Whether a file is read with a JSON schema.
pub fn schema_file(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "json" | "jsonc" | "json5" | "yaml" | "yml"
        )
    })
}

/// The label of the widget: the schema chosen, or the one the file was checked with.
fn label(chosen: Option<&Choice>, used: Option<String>) -> String {
    match (chosen, used) {
        (Some(Choice::Nothing), _) | (None, None) => tr!("yaml.no_schema").to_string(),
        (Some(Choice::Url { name, .. }), _) => trf!("yaml.schema", name = name),
        (None, Some(name)) => trf!("yaml.schema", name = name),
    }
}

pub fn show(ui: &mut egui::Ui, path: &Path) {
    let store = store::global();
    let chosen = store.choice(path);
    let text = label(chosen.as_ref(), store.used(path));
    let response = ui::status_text(ui, &text).on_hover_text(tr!("yaml.choose_schema"));
    let filter_id = egui::Id::unique("json_schema_filter");
    Popup::menu(&response)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui::menu_begin(ui);
            ui.set_min_width(320.0);
            let mut filter: String = ui.data_mut(|d| d.get_temp(filter_id).unwrap_or_default());
            ui::search_field(ui, &mut filter, tr!("yaml.search_schemas"), 300.0);
            ui.add_space(4.0);
            let mut picked: Option<Option<Choice>> = None;
            if ui::menu_item(ui, None, tr!("yaml.automatic_schema"), None, false).clicked() {
                picked = Some(None);
            }
            if ui::menu_item(ui, None, tr!("yaml.no_schema"), None, false).clicked() {
                picked = Some(Some(Choice::Nothing));
            }
            ui::menu_separator(ui);
            match store.catalog() {
                None => {
                    ui.label(if store.enabled() {
                        tr!("yaml.catalog_loading")
                    } else {
                        tr!("yaml.remote_schemas_off")
                    });
                }
                Some(catalog) => {
                    let needle = filter.to_lowercase();
                    egui::ScrollArea::vertical()
                        .max_height(320.0)
                        .show(ui, |ui| {
                            for entry in catalog
                                .iter()
                                .filter(|e| {
                                    needle.is_empty() || e.name.to_lowercase().contains(&needle)
                                })
                                .take(SHOWN)
                            {
                                if ui::menu_item(ui, None, &entry.name, None, false).clicked() {
                                    picked = Some(Some(Choice::Url {
                                        name: entry.name.clone(),
                                        url: entry.url.clone(),
                                    }));
                                }
                            }
                        });
                }
            }
            ui.data_mut(|d| d.insert_temp(filter_id, filter));
            if let Some(choice) = picked {
                store.choose(path, choice);
                ui.close();
            }
        });
}
