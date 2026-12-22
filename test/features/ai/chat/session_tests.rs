use super::*;
use crate::features::ai::{Message, ProviderKind};
use std::{cell::RefCell, sync::mpsc};

thread_local! {
    /// The last request the fake provider got, its events and its cancel flag.
    static REQUEST: RefCell<Option<ChatRequest>> = const { RefCell::new(None) };
    static SENDER: RefCell<Option<mpsc::Sender<Event>>> = const { RefCell::new(None) };
    static CANCEL: RefCell<Option<Arc<AtomicBool>>> = const { RefCell::new(None) };
}

/// A provider that answers what the test sends it.
fn fake(_: &ProviderConfig, request: ChatRequest) -> (Receiver<Event>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    REQUEST.with(|r| *r.borrow_mut() = Some(request));
    SENDER.with(|s| *s.borrow_mut() = Some(tx));
    CANCEL.with(|c| *c.borrow_mut() = Some(cancel.clone()));
    (rx, cancel)
}

fn answer(event: Event) {
    SENDER.with(|s| s.borrow().as_ref().unwrap().send(event).unwrap());
}

fn last_request() -> ChatRequest {
    REQUEST.with(|r| r.borrow().clone().unwrap())
}

fn config(id: &str, models: &[&str]) -> ProviderConfig {
    ProviderConfig {
        id: id.into(),
        kind: ProviderKind::Anthropic,
        name: id.to_uppercase(),
        base_url: None,
        models: models.iter().map(|m| m.to_string()).collect(),
    }
}

fn done(input: u64, output: u64) -> Event {
    Event::Done {
        stop: Some("end_turn".into()),
        input_tokens: input,
        output_tokens: output,
    }
}

/// A message starts a conversation titled after it; the answer streams into it, and its tokens
/// are kept once it is done.
#[test]
fn an_answer_streams_into_the_conversation() {
    let mut session = Session::new(fake);
    session.send("Hello there", "system".into(), &config("a", &["m"]), "m1");
    let request = last_request();
    assert_eq!(request.model, "m1");
    assert_eq!(request.system.as_deref(), Some("system"));
    assert_eq!(
        request.messages,
        vec![Message {
            role: Role::User,
            content: "Hello there".into()
        }]
    );
    assert!(session.streaming());
    answer(Event::Text("Hi".into()));
    answer(Event::Text(" you".into()));
    let polled = session.poll();
    assert!(polled.changed && !polled.finished);
    let conversation = session.store.active().unwrap();
    assert_eq!(conversation.title, "Hello there");
    assert_eq!(conversation.turns.last().unwrap().content, "Hi you");
    answer(done(12, 3));
    assert!(session.poll().finished);
    assert!(!session.streaming());
    let conversation = session.store.active().unwrap();
    assert_eq!(
        conversation.usage,
        Some(Usage {
            input: 12,
            output: 3
        })
    );
    assert_eq!(conversation.turns.len(), 2);
    // The next message goes with the conversation so far.
    session.send("And?", "system".into(), &config("a", &["m"]), "m1");
    assert_eq!(last_request().messages.len(), 3);
}

/// A failure takes the place of the answer; Retry asks again without it.
#[test]
fn a_failure_is_shown_and_retried() {
    let mut session = Session::new(fake);
    session.send("Q", "s".into(), &config("a", &[]), "m");
    answer(Event::Error("401 Unauthorized".into()));
    assert!(session.poll().finished);
    let turns = &session.store.active().unwrap().turns;
    assert_eq!(turns.len(), 2);
    assert!(turns[1].error);
    assert_eq!(turns[1].content, "401 Unauthorized");
    assert!(session.regenerate("s".into(), &config("a", &[]), "m"));
    assert_eq!(last_request().messages.len(), 1, "the error is not sent");
    assert!(session.streaming());
}

/// Stop keeps what came of the answer, and an answer without a word goes.
#[test]
fn stopping_keeps_what_came() {
    let mut session = Session::new(fake);
    session.send("Q", "s".into(), &config("a", &[]), "m");
    answer(Event::Text("part".into()));
    session.poll();
    session.stop();
    assert!(CANCEL.with(|c| c.borrow().as_ref().unwrap().load(Ordering::Relaxed)));
    assert_eq!(session.store.active().unwrap().turns.len(), 2);
    session.send("Again", "s".into(), &config("a", &[]), "m");
    session.stop();
    let turns = &session.store.active().unwrap().turns;
    assert_eq!(turns.len(), 3, "no empty answer");
    assert_eq!(turns[2].content, "Again");
    // A provider gone without a word ends the answer too.
    assert!(session.regenerate("s".into(), &config("a", &[]), "m"));
    SENDER.with(|s| s.borrow_mut().take());
    assert!(session.poll().finished);
    assert!(!session.streaming());
}

/// Edit takes the last message back, and what came after it.
#[test]
fn the_last_message_can_be_edited() {
    let mut session = Session::new(fake);
    session.send("First", "s".into(), &config("a", &[]), "m");
    answer(Event::Text("Answer".into()));
    answer(done(1, 1));
    session.poll();
    assert_eq!(session.edit_last().as_deref(), Some("First"));
    let conversation = session.store.active().unwrap();
    assert!(conversation.turns.is_empty());
    assert_eq!(conversation.usage, None);
}

/// The provider and model chosen for a conversation, as long as they are set up; else those of
/// Settings.
#[test]
fn conversations_resolve_their_provider_and_model() {
    let providers = vec![config("p1", &["m1", "m2"]), config("p2", &[])];
    let default = Some((providers[0].clone(), "m2".to_string()));
    let resolved = |p: Option<&str>, m: Option<&str>, d: Option<(ProviderConfig, String)>| {
        resolve(p, m, &providers, d).map(|(config, model)| (config.id, model))
    };
    let pair = |p: &str, m: &str| Some((p.to_string(), m.to_string()));
    assert_eq!(resolved(None, None, default.clone()), pair("p1", "m2"));
    assert_eq!(
        resolved(Some("p1"), Some("m1"), default.clone()),
        pair("p1", "m1")
    );
    assert_eq!(
        resolved(Some("p1"), None, default.clone()),
        pair("p1", "m2")
    );
    assert_eq!(
        resolved(Some("p2"), None, default.clone()),
        pair("p1", "m2")
    );
    assert_eq!(
        resolved(Some("gone"), Some("x"), default.clone()),
        pair("p1", "m2")
    );
    assert_eq!(resolved(Some("p1"), None, None), pair("p1", "m1"));
    assert_eq!(resolved(None, None, None), None);
}

/// Deleting the conversation being answered stops its answer.
#[test]
fn deleting_stops_the_answer() {
    let mut session = Session::new(fake);
    session.send("Q", "s".into(), &config("a", &[]), "m");
    let id = session.store.active.unwrap();
    session.delete(id);
    assert!(!session.streaming());
    assert!(session.store.conversations.is_empty());
}
