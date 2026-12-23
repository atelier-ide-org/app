use super::*;
use serde_json::json;

fn set_up() -> Settings {
    let mut settings = Settings::default();
    settings.add(ProviderKind::Anthropic);
    settings.add(ProviderKind::Ollama);
    settings
}

#[test]
fn the_assistant_is_off_until_a_provider_is_added() {
    let mut settings = Settings::default();
    assert!(!settings.enabled());
    assert_eq!(settings.resolve(Use::Chat), None);
    let id = settings.add(ProviderKind::Anthropic);
    assert_eq!(id, "anthropic");
    assert!(settings.enabled());
    // The first provider is the chat's.
    assert_eq!(
        settings.chat,
        Some(Choice {
            provider: "anthropic".into(),
            model: String::new()
        })
    );
    settings.enabled = false;
    assert_eq!(settings.resolve(Use::Chat), None);
}

#[test]
fn the_ids_and_names_of_providers_of_one_kind_differ() {
    let mut settings = Settings::default();
    assert_eq!(
        settings.add(ProviderKind::OpenAiCompatible),
        "openai-compatible"
    );
    assert_eq!(
        settings.add(ProviderKind::OpenAiCompatible),
        "openai-compatible-2"
    );
    assert_ne!(settings.providers[0].name, settings.providers[1].name);
}

#[test]
fn each_use_has_its_model_or_the_default_of_its_kind() {
    let mut settings = set_up();
    let (config, model) = settings.resolve(Use::Chat).unwrap();
    assert_eq!(config.id, "anthropic");
    assert_eq!(model, "claude-opus-5-5");
    // The commit messages and the actions take the chat's provider and model.
    settings.chat.as_mut().unwrap().model = "claude-sonnet-5-5".into();
    assert_eq!(
        settings.resolve(Use::CommitMessage).unwrap().1,
        "claude-sonnet-5-5"
    );
    assert_eq!(
        settings.resolve(Use::Actions).unwrap().1,
        "claude-sonnet-5-5"
    );
    // The completion takes the chat's provider with the completion model of its kind.
    assert_eq!(
        settings.resolve(Use::Completion).unwrap().1,
        "claude-haiku-5-5"
    );
    settings.completion = Some(Choice {
        provider: "ollama".into(),
        model: "qwen2.5-coder:1.5b".into(),
    });
    let (config, model) = settings.resolve(Use::Completion).unwrap();
    assert_eq!(config.kind, ProviderKind::Ollama);
    assert_eq!(model, "qwen2.5-coder:1.5b");
    settings.inline_completion = false;
    assert_eq!(settings.resolve(Use::Completion), None);
}

#[test]
fn a_compatible_server_needs_a_model_chosen() {
    let mut settings = Settings::default();
    settings.add(ProviderKind::OpenAiCompatible);
    assert_eq!(settings.resolve(Use::Chat), None);
    settings.chat.as_mut().unwrap().model = "deepseek-chat".into();
    assert_eq!(settings.resolve(Use::Chat).unwrap().1, "deepseek-chat");
    // Its completion falls back on the chat's model: it has no default of its own.
    assert_eq!(
        settings.resolve(Use::Completion).unwrap().1,
        "deepseek-chat"
    );
}

#[test]
fn removing_a_provider_removes_the_choices_that_named_it() {
    let mut settings = set_up();
    settings.commit_message = Some(Choice {
        provider: "ollama".into(),
        model: String::new(),
    });
    settings.remove("ollama");
    assert_eq!(settings.commit_message, None);
    assert!(settings.chat.is_some());
    settings.remove("anthropic");
    assert_eq!(settings.chat, None);
    assert!(!settings.enabled());
}

#[test]
fn the_models_offered_are_the_ticked_ones_or_the_suggested_ones() {
    let mut settings = set_up();
    assert_eq!(
        models_for(&settings.providers[0]),
        vec!["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
    );
    settings.providers[0].models = vec!["claude-haiku-5-5".into()];
    assert_eq!(models_for(&settings.providers[0]), vec!["claude-haiku-5-5"]);
}

#[test]
fn the_settings_go_through_json_and_back() {
    let mut settings = set_up();
    settings.providers[1].base_url = Some("http://gpu-box:11434".into());
    settings.providers[0].models = vec!["claude-opus-5-5".into()];
    settings.completion_delay_ms = 250;
    let json = json!({"theme": 1, "ai": serde_json::to_value(&settings).unwrap()});
    assert_eq!(from_settings_json(&json), settings);
    // Missing or unreadable: the defaults, inline completion on.
    let defaults = from_settings_json(&json!({"ai": 3}));
    assert_eq!(defaults, Settings::default());
    assert!(defaults.inline_completion);
    assert_eq!(defaults.completion_delay_ms, DEFAULT_DELAY_MS);
    // The kinds are written in snake case.
    let text = serde_json::to_string(&settings).unwrap();
    assert!(text.contains("\"anthropic\""));
}

#[test]
fn the_typed_keys_are_not_in_the_settings_nor_their_debug() {
    let mut draft = Draft::of(&set_up());
    draft
        .keys
        .0
        .insert("anthropic".into(), "sk-ant-very-secret".into());
    let text = serde_json::to_string(&draft.settings).unwrap();
    assert!(!text.contains("sk-ant-very-secret"));
    assert!(!format!("{draft:?}").contains("sk-ant-very-secret"));
    // A typed key makes the page modified, so that Apply saves it.
    assert_ne!(draft, Draft::of(&set_up()));
}

#[test]
fn applying_the_keys_forgets_them() {
    let previous = set_up();
    let mut draft = Draft::of(&previous);
    draft.keys.0.insert("anthropic".into(), "k".into());
    draft.settings.remove("ollama");
    assert_eq!(apply_keys(&mut draft, &previous), Ok(()));
    assert!(draft.keys.0.is_empty());
}
