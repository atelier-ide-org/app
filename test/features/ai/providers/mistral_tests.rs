use super::*;

#[test]
fn the_fim_body_has_the_prefix_as_prompt_and_the_suffix() {
    assert_eq!(
        fim_body("codestral-latest", "def f(", "):\n    pass\n"),
        json!({
            "model": "codestral-latest",
            "prompt": "def f(",
            "suffix": "):\n    pass\n",
            "max_tokens": crate::features::ai::providers::COMPLETION_TOKENS,
        })
    );
}

#[test]
fn the_fim_answer_is_the_message_of_the_first_choice() {
    let json =
        json!({"choices": [{"index": 0, "message": {"role": "assistant", "content": "a, b\n"}}]});
    assert_eq!(fim_text(&json).as_deref(), Some("a, b"));
    assert_eq!(fim_text(&json!({})), None);
}

#[test]
fn only_codestral_fills_in_the_middle() {
    assert!(fills_in_the_middle("codestral-latest"));
    assert!(fills_in_the_middle("Codestral-2508"));
    assert!(!fills_in_the_middle("mistral-large-latest"));
}

#[test]
fn the_chat_is_openai_s_with_mistral_s_dialect() {
    let mistral = Mistral::new("https://api.mistral.ai/v1".into(), Some("k".into()));
    assert_eq!(mistral.chat.dialect, Dialect::MISTRAL);
    assert_eq!(mistral.chat.base, "https://api.mistral.ai/v1");
}
