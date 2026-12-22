use super::*;

fn env_with(name: &'static str, value: &'static str) -> impl Fn(&str) -> Option<String> {
    move |asked| (asked == name).then(|| value.to_string())
}

#[test]
fn the_saved_key_comes_before_the_environment() {
    let env = env_with("ANTHROPIC_API_KEY", "from-env");
    assert_eq!(
        resolve(Some(ProviderKind::Anthropic), Some("saved".into()), &env).as_deref(),
        Some("saved")
    );
    assert_eq!(
        resolve(Some(ProviderKind::Anthropic), None, &env).as_deref(),
        Some("from-env")
    );
    // An empty saved key is none.
    assert_eq!(
        resolve(Some(ProviderKind::Anthropic), Some(" ".into()), &env).as_deref(),
        Some("from-env")
    );
}

#[test]
fn each_kind_reads_its_own_variable() {
    for (kind, name) in [
        (ProviderKind::Anthropic, "ANTHROPIC_API_KEY"),
        (ProviderKind::OpenAi, "OPENAI_API_KEY"),
        (ProviderKind::Gemini, "GEMINI_API_KEY"),
        (ProviderKind::Mistral, "MISTRAL_API_KEY"),
    ] {
        assert_eq!(kind.env_var(), Some(name));
        let env = env_with(name, " k ");
        assert_eq!(resolve(Some(kind), None, &env).as_deref(), Some("k"));
        // Not the variable of another kind.
        let other = env_with("SOME_OTHER_KEY", "k");
        assert_eq!(resolve(Some(kind), None, &other), None);
    }
    let env = env_with("OPENAI_API_KEY", "k");
    assert_eq!(
        resolve(Some(ProviderKind::OpenAiCompatible), None, &env),
        None
    );
    assert_eq!(resolve(Some(ProviderKind::Ollama), None, &env), None);
    // A provider that is not set up has no variable.
    assert_eq!(resolve(None, None, &env), None);
}

#[test]
fn the_tests_never_touch_the_store_of_the_machine() {
    assert_eq!(stored("anthropic"), None);
    assert!(set("test-provider", Some("k")).is_ok());
    // What was set is cached, but `stored` stays out of the store in the tests.
    assert_eq!(stored("test-provider"), None);
}
