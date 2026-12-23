use super::*;
use crate::features::ai::Message;

fn request() -> ChatRequest {
    ChatRequest {
        model: "gpt-5".into(),
        system: Some("Be brief.".into()),
        messages: vec![
            Message {
                role: Role::User,
                content: "Hi".into(),
            },
            Message {
                role: Role::Assistant,
                content: "Hello".into(),
            },
        ],
        max_tokens: 1000,
    }
}

fn feed(lines: &[&str]) -> Vec<Event> {
    let mut parser = Parser::default();
    let mut events = Vec::new();
    for line in lines {
        events.extend(parser.line(line));
    }
    events
}

#[test]
fn the_body_of_openai_puts_the_system_first_and_asks_for_the_usage() {
    assert_eq!(
        body(&request(), Dialect::OPENAI),
        json!({
            "model": "gpt-5",
            "messages": [
                {"role": "system", "content": "Be brief."},
                {"role": "user", "content": "Hi"},
                {"role": "assistant", "content": "Hello"},
            ],
            "max_completion_tokens": 1000,
            "stream": true,
            "stream_options": {"include_usage": true},
        })
    );
}

#[test]
fn a_compatible_server_gets_max_tokens_and_mistral_no_stream_options() {
    let compatible = body(&request(), Dialect::COMPATIBLE);
    assert_eq!(compatible["max_tokens"], 1000);
    assert!(compatible.get("max_completion_tokens").is_none());
    assert_eq!(compatible["stream_options"]["include_usage"], true);
    let mistral = body(&request(), Dialect::MISTRAL);
    assert_eq!(mistral["max_tokens"], 1000);
    assert!(mistral.get("stream_options").is_none());
}

#[test]
fn a_stream_gives_the_text_until_done_with_the_usage() {
    let events = feed(&[
        r#"data: {"id":"c","choices":[{"index":0,"delta":{"role":"assistant","content":""}}]}"#,
        "",
        r#"data: {"id":"c","choices":[{"index":0,"delta":{"content":"Hel"}}]}"#,
        r#"data: {"id":"c","choices":[{"index":0,"delta":{"content":"lo"},"finish_reason":null}]}"#,
        r#"data: {"id":"c","choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}"#,
        r#"data: {"id":"c","choices":[],"usage":{"prompt_tokens":9,"completion_tokens":2,"total_tokens":11}}"#,
        "data: [DONE]",
    ]);
    assert_eq!(
        events,
        vec![
            Event::Text("Hel".into()),
            Event::Text("lo".into()),
            Event::Done {
                stop: Some("stop".into()),
                input_tokens: 9,
                output_tokens: 2,
            },
        ]
    );
}

#[test]
fn a_refusal_and_a_filtered_answer_are_shown() {
    let events = feed(&[
        r#"data: {"choices":[{"delta":{"refusal":"I can't help with that."}}]}"#,
        r#"data: {"choices":[{"delta":{},"finish_reason":"content_filter"}]}"#,
    ]);
    assert_eq!(events[0], Event::Text("I can't help with that.".into()));
    assert_eq!(events[1], Event::Text(format!("\n\n{}", tr!("ai.refused"))));
}

#[test]
fn an_error_in_the_stream_gives_its_message() {
    let events = feed(&[r#"data: {"error":{"message":"Rate limit reached","type":"requests"}}"#]);
    assert_eq!(events, vec![Event::Error("Rate limit reached".into())]);
}

#[test]
fn the_key_is_a_bearer_and_optional() {
    let with = OpenAi {
        base: String::new(),
        key: Some("sk-1".into()),
        dialect: Dialect::OPENAI,
    };
    assert_eq!(
        with.headers(),
        vec![("authorization", "Bearer sk-1".to_string())]
    );
    let without = OpenAi {
        base: String::new(),
        key: None,
        dialect: Dialect::COMPATIBLE,
    };
    assert!(without.headers().is_empty());
}
