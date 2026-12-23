use super::*;
use crate::features::ai::Message;

fn request(system: Option<&str>) -> ChatRequest {
    ChatRequest {
        model: "claude-opus-5-5".into(),
        system: system.map(str::to_string),
        messages: vec![
            Message {
                role: Role::User,
                content: "Hi".into(),
            },
            Message {
                role: Role::Assistant,
                content: "Hello".into(),
            },
            Message {
                role: Role::User,
                content: "Explain".into(),
            },
        ],
        max_tokens: 4096,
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
fn the_body_has_the_cached_system_block_and_no_sampling_nor_thinking() {
    assert_eq!(
        body(&request(Some("Be brief."))),
        json!({
            "model": "claude-opus-5-5",
            "max_tokens": 4096,
            "system": [{"type": "text", "text": "Be brief.", "cache_control": {"type": "ephemeral"}}],
            "messages": [
                {"role": "user", "content": "Hi"},
                {"role": "assistant", "content": "Hello"},
                {"role": "user", "content": "Explain"},
            ],
            "stream": true,
        })
    );
    let without = body(&request(None));
    assert!(without.get("system").is_none());
    for field in ["temperature", "top_p", "top_k", "thinking"] {
        assert!(without.get(field).is_none(), "{field}");
    }
}

#[test]
fn a_stream_gives_the_text_then_the_end_with_the_tokens() {
    let events = feed(&[
        "event: message_start",
        r#"data: {"type":"message_start","message":{"id":"m","usage":{"input_tokens":12,"cache_read_input_tokens":100,"output_tokens":1}}}"#,
        "",
        "event: ping",
        r#"data: {"type":"ping"}"#,
        r#"data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}"#,
        r#"data: {"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"hmm"}}"#,
        r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Hel"}}"#,
        r#"data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"lo"}}"#,
        r#"data: {"type":"content_block_stop","index":1}"#,
        r#"data: {"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":7}}"#,
        r#"data: {"type":"message_stop"}"#,
    ]);
    assert_eq!(
        events,
        vec![
            Event::Text("Hel".into()),
            Event::Text("lo".into()),
            Event::Done {
                stop: Some("end_turn".into()),
                input_tokens: 112,
                output_tokens: 7,
            },
        ]
    );
}

#[test]
fn a_refusal_is_shown_as_one() {
    let events = feed(&[
        r#"data: {"type":"message_start","message":{"usage":{"input_tokens":5,"output_tokens":0}}}"#,
        r#"data: {"type":"message_delta","delta":{"stop_reason":"refusal"},"usage":{"output_tokens":0}}"#,
        r#"data: {"type":"message_stop"}"#,
    ]);
    assert_eq!(events.len(), 2);
    assert_eq!(events[0], Event::Text(tr!("ai.refused").to_string()));
    assert!(matches!(
        &events[1],
        Event::Done { stop: Some(stop), .. } if stop == "refusal"
    ));
}

#[test]
fn an_error_event_gives_its_message() {
    let events = feed(&[
        r#"data: {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#,
    ]);
    assert_eq!(events, vec![Event::Error("Overloaded".into())]);
}

#[test]
fn a_stream_cut_after_text_ends_complete() {
    let mut parser = Parser::default();
    parser.line(r#"data: {"type":"content_block_delta","delta":{"type":"text_delta","text":"x"}}"#);
    assert!(matches!(parser.end()[..], [Event::Done { .. }]));
    assert!(matches!(Parser::default().end()[..], [Event::Error(_)]));
}

#[test]
fn the_models_are_the_ids_of_the_list() {
    let json = json!({"data": [{"id": "claude-sonnet-5-5", "type": "model"}, {"id": "claude-opus-5-5"}], "has_more": false});
    assert_eq!(
        model_ids(&json),
        vec!["claude-opus-5-5", "claude-sonnet-5-5"]
    );
}
