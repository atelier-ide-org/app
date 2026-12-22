use super::*;
use crate::features::ai::{Message, Role};

#[test]
fn the_chat_body_has_the_system_message_and_streams() {
    let request = ChatRequest {
        model: "qwen2.5-coder".into(),
        system: Some("Be brief.".into()),
        messages: vec![Message {
            role: Role::User,
            content: "Hi".into(),
        }],
        max_tokens: 512,
    };
    assert_eq!(
        body(&request),
        json!({
            "model": "qwen2.5-coder",
            "messages": [
                {"role": "system", "content": "Be brief."},
                {"role": "user", "content": "Hi"},
            ],
            "stream": true,
            "options": {"num_predict": 512},
        })
    );
}

#[test]
fn the_generate_body_fills_in_the_middle_without_streaming() {
    assert_eq!(
        generate_body("qwen2.5-coder", "let x = ", ";"),
        json!({
            "model": "qwen2.5-coder",
            "prompt": "let x = ",
            "suffix": ";",
            "stream": false,
            "options": {"num_predict": crate::features::ai::providers::COMPLETION_TOKENS},
        })
    );
}

#[test]
fn each_line_is_a_piece_and_the_last_has_the_counts() {
    let mut parser = Parser::default();
    let mut events = Vec::new();
    for line in [
        r#"{"model":"m","message":{"role":"assistant","content":"Hel"},"done":false}"#,
        r#"{"model":"m","message":{"role":"assistant","content":"lo"},"done":false}"#,
        r#"{"model":"m","message":{"role":"assistant","content":""},"done":true,"done_reason":"stop","prompt_eval_count":26,"eval_count":3}"#,
    ] {
        events.extend(parser.line(line));
    }
    assert_eq!(
        events,
        vec![
            Event::Text("Hel".into()),
            Event::Text("lo".into()),
            Event::Done {
                stop: Some("stop".into()),
                input_tokens: 26,
                output_tokens: 3,
            },
        ]
    );
}

#[test]
fn an_error_line_gives_its_message() {
    let mut parser = Parser::default();
    assert_eq!(
        parser.line(r#"{"error":"model 'llama9' not found"}"#),
        vec![Event::Error("model 'llama9' not found".into())]
    );
}

#[test]
fn the_models_are_the_names_of_the_tags() {
    let json = json!({"models": [{"name": "qwen2.5-coder:7b"}, {"name": "llama3.2:latest"}]});
    assert_eq!(
        model_names(&json),
        vec!["llama3.2:latest", "qwen2.5-coder:7b"]
    );
    assert!(cannot_insert(
        "registry.ollama.ai/library/llama3.2:latest does not support insert"
    ));
}
