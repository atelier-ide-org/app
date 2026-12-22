use super::*;
use crate::features::ai::Message;

fn feed(lines: &[&str]) -> Vec<Event> {
    let mut parser = Parser::default();
    let mut events = Vec::new();
    for line in lines {
        events.extend(parser.line(line));
    }
    events.extend(parser.end());
    events
}

#[test]
fn the_body_has_contents_with_user_and_model_and_the_system_instruction() {
    let request = ChatRequest {
        model: "gemini-2.5-pro".into(),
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
        max_tokens: 2048,
    };
    assert_eq!(
        body(&request),
        json!({
            "contents": [
                {"role": "user", "parts": [{"text": "Hi"}]},
                {"role": "model", "parts": [{"text": "Hello"}]},
            ],
            "systemInstruction": {"parts": [{"text": "Be brief."}]},
            "generationConfig": {"maxOutputTokens": 2048},
        })
    );
}

#[test]
fn the_address_names_the_model_and_asks_for_events() {
    assert_eq!(
        stream_url("https://g", "models/gemini-2.5-flash"),
        "https://g/v1beta/models/gemini-2.5-flash:streamGenerateContent?alt=sse"
    );
}

#[test]
fn a_stream_gives_the_text_and_ends_with_the_tokens() {
    let events = feed(&[
        r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"thinking","thought":true},{"text":"Hel"}]}}],"usageMetadata":{"promptTokenCount":4}}"#,
        "",
        r#"data: {"candidates":[{"content":{"role":"model","parts":[{"text":"lo"}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":4,"candidatesTokenCount":2}}"#,
    ]);
    assert_eq!(
        events,
        vec![
            Event::Text("Hel".into()),
            Event::Text("lo".into()),
            Event::Done {
                stop: Some("STOP".into()),
                input_tokens: 4,
                output_tokens: 2,
            },
        ]
    );
}

#[test]
fn a_blocked_prompt_is_a_refusal() {
    let events = feed(&[r#"data: {"promptFeedback":{"blockReason":"SAFETY"}}"#]);
    assert_eq!(events[0], Event::Text(tr!("ai.refused").to_string()));
    assert!(matches!(&events[1], Event::Done { stop: Some(s), .. } if s == "SAFETY"));
}

#[test]
fn an_error_gives_its_message() {
    let mut parser = Parser::default();
    assert_eq!(
        parser.line(r#"data: {"error":{"code":400,"message":"API key not valid","status":"INVALID_ARGUMENT"}}"#),
        vec![Event::Error("API key not valid".into())]
    );
}

#[test]
fn the_models_are_those_that_generate_content() {
    let json = json!({"models": [
        {"name": "models/gemini-2.5-pro", "supportedGenerationMethods": ["generateContent", "countTokens"]},
        {"name": "models/text-embedding-004", "supportedGenerationMethods": ["embedContent"]},
    ]});
    assert_eq!(model_ids(&json), vec!["gemini-2.5-pro"]);
}
