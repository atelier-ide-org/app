use super::*;
use serde_json::json;

fn config(kind: ProviderKind, base_url: Option<&str>) -> ProviderConfig {
    ProviderConfig {
        id: "p".into(),
        kind,
        name: "P".into(),
        base_url: base_url.map(str::to_string),
        models: Vec::new(),
    }
}

#[test]
fn the_base_url_is_the_provider_s_or_the_kind_s_without_a_final_slash() {
    assert_eq!(
        base_url(&config(ProviderKind::Anthropic, None)),
        "https://api.anthropic.com"
    );
    assert_eq!(
        base_url(&config(
            ProviderKind::OpenAiCompatible,
            Some(" https://openrouter.ai/api/v1/ ")
        )),
        "https://openrouter.ai/api/v1"
    );
    assert_eq!(
        base_url(&config(ProviderKind::Ollama, Some(""))),
        "http://localhost:11434"
    );
}

#[test]
fn an_http_error_gives_the_status_and_the_message_of_each_api() {
    // Anthropic, OpenAI and Gemini.
    let anthropic =
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#;
    let message = api_error(401, anthropic);
    assert!(message.contains("401"), "{message}");
    assert!(message.contains("invalid x-api-key"), "{message}");
    // Ollama.
    let message = api_error(404, r#"{"error":"model 'x' not found"}"#);
    assert!(message.contains("model 'x' not found"), "{message}");
    // Mistral.
    let message = api_error(422, r#"{"message":"Extra inputs are not permitted"}"#);
    assert!(message.contains("Extra inputs"), "{message}");
    // Not JSON: the body; empty: the name of the status.
    assert!(api_error(502, "<html>bad gateway</html>").contains("bad gateway"));
    assert!(api_error(429, "").contains("Too Many Requests"));
}

#[test]
fn the_key_is_taken_out_of_a_message() {
    let message = redact(
        "Incorrect API key provided: sk-secret-123.",
        Some("sk-secret-123"),
    );
    assert_eq!(message, "Incorrect API key provided: ***.");
    assert_eq!(redact("nothing", None), "nothing");
}

#[test]
fn the_data_of_a_server_sent_event_is_after_data() {
    assert_eq!(sse_data("data: {\"a\":1}"), Some("{\"a\":1}"));
    assert_eq!(sse_data("data:[DONE]"), Some("[DONE]"));
    assert_eq!(sse_data("event: ping"), None);
    assert_eq!(sse_data(""), None);
    assert_eq!(sse_data(": comment"), None);
}

#[test]
fn a_completion_by_chat_marks_the_caret_and_asks_for_code_only() {
    let request = completion_request("m", "fn main() {\n    let x = ", ";\n}\n", "rust");
    assert_eq!(request.model, "m");
    assert_eq!(request.max_tokens, COMPLETION_TOKENS);
    assert_eq!(request.messages.len(), 1);
    assert_eq!(request.messages[0].role, Role::User);
    assert_eq!(
        request.messages[0].content,
        "fn main() {\n    let x = <CURSOR>;\n}\n"
    );
    let system = request.system.unwrap();
    assert!(system.contains("rust"));
    assert!(system.contains("<CURSOR>"));
}

#[test]
fn the_context_of_a_completion_is_cut_on_characters() {
    let prefix = "é".repeat(PREFIX_CHARS + 10);
    let suffix = "à".repeat(SUFFIX_CHARS + 10);
    let (p, s) = completion_context(&prefix, &suffix);
    assert_eq!(p.chars().count(), PREFIX_CHARS);
    assert_eq!(s.chars().count(), SUFFIX_CHARS);
    assert_eq!(completion_context("ab", "cd"), ("ab", "cd"));
    assert_eq!(tail("abcdef", 3), "def");
    assert_eq!(tail("abc", 0), "");
    assert_eq!(head("abcdef", 2), "ab");
}

#[test]
fn the_fences_of_an_answer_are_taken_off() {
    assert_eq!(strip_fences("```rust\nlet y = 1;\n```"), "let y = 1;");
    assert_eq!(strip_fences("```\nx + 1\n```\n"), "x + 1");
    assert_eq!(strip_fences("  x + 1\n"), "  x + 1");
    assert_eq!(strip_fences(""), "");
}

#[test]
fn an_answer_that_stops_without_its_end_is_complete_only_with_text() {
    assert_eq!(
        unfinished(true, None, 3, 4),
        vec![Event::Done {
            stop: None,
            input_tokens: 3,
            output_tokens: 4
        }]
    );
    assert!(matches!(
        unfinished(false, None, 0, 0)[..],
        [Event::Error(_)]
    ));
}

#[test]
fn the_ids_of_a_list_of_models_are_sorted() {
    let json = json!({"data": [{"id": "b"}, {"id": "a"}, {"object": "x"}]});
    assert_eq!(data_ids(&json), vec!["a", "b"]);
}

#[test]
fn each_kind_has_its_defaults() {
    assert_eq!(
        ProviderKind::Anthropic.default_model(Use::Chat),
        "claude-opus-5-5"
    );
    assert_eq!(
        ProviderKind::Anthropic.default_model(Use::Completion),
        "claude-haiku-5-5"
    );
    assert_eq!(
        ProviderKind::Anthropic.suggested_models(),
        ["claude-opus-5-5", "claude-sonnet-5-5", "claude-haiku-5-5"]
    );
    assert_eq!(
        ProviderKind::Mistral.default_model(Use::Completion),
        "codestral-latest"
    );
    assert_eq!(ProviderKind::OpenAiCompatible.default_model(Use::Chat), "");
    assert!(!ProviderKind::Ollama.takes_key());
    assert!(!ProviderKind::OpenAiCompatible.needs_key());
    assert!(ProviderKind::OpenAiCompatible.takes_key());
}
