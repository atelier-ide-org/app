use super::*;

#[test]
fn a_bundle_keeps_the_options_of_the_user_not_those_of_the_machine() {
    let settings = json!({
        "theme": 1,
        "font_size": 15.0,
        "fonts": {"interface": "Inter", "code": "Fira Code"},
        "recent": ["/a", "/b"],
        "mcp_choices": {"x|claude": true},
    });
    let bundle = bundle(
        &settings,
        "[{\"abbreviation\": \"x\", \"text\": \"y\"}]",
        "foo\n\nbar\n",
    );
    assert_eq!(bundle["settings"]["theme"], 1);
    assert_eq!(bundle["settings"]["fonts"]["code"], "Fira Code");
    assert!(bundle["settings"].get("recent").is_none());
    assert!(bundle["settings"].get("mcp_choices").is_none());
    assert_eq!(bundle["templates"][0]["abbreviation"], "x");
    assert_eq!(bundle["dictionary"], json!(["foo", "bar"]));
}

#[test]
fn applying_a_bundle_changes_only_what_differs() {
    let bundle = json!({
        "atelier_settings": 1,
        "settings": {"theme": 2, "font_size": 14.0, "fonts": {"interface": "A", "code": "B"}, "recent": ["/x"]},
        "templates": [],
        "dictionary": ["mot"],
    });
    let mut settings = json!({"theme": 0, "font_size": 14.0, "recent": ["/mine"]});
    let imported = apply(&bundle, &mut settings).unwrap();
    // The theme and the fonts changed; the size was the same; the recent projects are not taken.
    assert_eq!(imported.changed, 2);
    assert_eq!(settings["theme"], 2);
    assert_eq!(settings["fonts"]["code"], "B");
    assert_eq!(settings["recent"], json!(["/mine"]));
    assert!(
        imported.templates.is_none(),
        "an empty list does not erase the templates"
    );
    assert_eq!(imported.dictionary.as_deref(), Some("mot\n"));
}

#[test]
fn the_themes_of_the_user_travel_with_the_settings() {
    let base = std::env::temp_dir().join(format!("atelier-portable-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (here, there) = (base.join("here"), base.join("there"));
    fs::create_dir_all(&here).unwrap();
    fs::write(here.join("night.json"), r#"{"name": "Night"}"#).unwrap();
    fs::write(here.join("notes.txt"), "not a theme").unwrap();
    let settings = json!({"theme": 0, "theme_name": "Night", "theme_follow_system": true});
    let mut bundle = bundle(&settings, "", "");
    assert_eq!(bundle["settings"]["theme_name"], "Night");
    assert_eq!(bundle["settings"]["theme_follow_system"], true);
    bundle["themes"] = theme_files(&here);
    assert_eq!(
        bundle["themes"],
        json!({"night.json": r#"{"name": "Night"}"#})
    );
    // Written where they are not, once; a name that leaves the folder is not.
    bundle["themes"]["../evil.json"] = json!("{}");
    bundle["themes"]["script.sh"] = json!("rm");
    assert_eq!(write_theme_files(&bundle, &there).unwrap(), 1);
    assert_eq!(
        fs::read_to_string(there.join("night.json")).unwrap(),
        r#"{"name": "Night"}"#
    );
    assert_eq!(fs::read_dir(&there).unwrap().count(), 1);
    assert!(!base.join("evil.json").exists());
    assert_eq!(write_theme_files(&bundle, &there).unwrap(), 0, "the same");
    assert_eq!(write_theme_files(&json!({}), &there).unwrap(), 0);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn another_file_is_refused() {
    assert!(apply(&json!({"theme": 1}), &mut json!({})).is_err());
}

#[test]
fn a_bundle_has_the_ai_providers_but_never_a_key() {
    use crate::features::ai::{ProviderKind, settings};
    let mut ai = settings::Settings::default();
    ai.add(ProviderKind::Anthropic);
    let mut draft = settings::Draft::of(&ai);
    draft
        .keys
        .0
        .insert("anthropic".into(), "sk-ant-never-exported".into());
    let ide = super::super::Settings {
        ai: draft.settings.clone(),
        ..Default::default()
    };
    let bundle = bundle(&serde_json::to_value(&ide).unwrap(), "[]", "");
    assert_eq!(
        bundle["settings"]["ai"]["providers"][0]["kind"],
        "anthropic"
    );
    assert_eq!(bundle["settings"]["ai"]["chat"]["provider"], "anthropic");
    assert!(!bundle.to_string().contains("sk-ant-never-exported"));
}
