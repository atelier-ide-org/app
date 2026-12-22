use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-ai-chats-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The conversations come back as they were saved: their turns, errors, provider, model and
/// usage, and the one shown.
#[test]
fn conversations_survive_their_file() {
    let dir = temp_dir("round-trip");
    let file = Store::file(&dir, Path::new("/projects/app"));
    let mut store = Store::default();
    let first = store.create(None, None);
    store
        .get_mut(first)
        .unwrap()
        .turns
        .push(Turn::user("Hello"));
    let second = store.create(Some("anthropic".into()), Some("claude".into()));
    let conversation = store.get_mut(second).unwrap();
    conversation.title = "Parse JSON".into();
    conversation.turns = vec![
        Turn::user("How?"),
        Turn::assistant("Like this:\n```rust\nserde_json::from_str(s)\n```"),
        Turn::error("401 Unauthorized"),
    ];
    conversation.usage = Some(Usage {
        input: 1200,
        output: 80,
    });
    store.save(&file).unwrap();
    assert!(file.starts_with(dir.join("ai_chats")));
    let loaded = Store::load(&file);
    assert_eq!(loaded, store);
    assert_eq!(loaded.active, Some(second));
    assert_eq!(loaded.conversations[0].id, second, "the most recent first");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_file_is_no_conversation() {
    let dir = temp_dir("missing");
    assert_eq!(Store::load(&dir.join("none.json")), Store::default());
    // A conversation shown that is gone: the first is shown.
    let file = dir.join("store.json");
    std::fs::write(
        &file,
        r#"{"conversations":[{"id":4,"title":"a","turns":[]}],"active":9}"#,
    )
    .unwrap();
    assert_eq!(Store::load(&file).active, Some(4));
    assert_ne!(
        Store::file(&dir, Path::new("/a")),
        Store::file(&dir, Path::new("/b")),
        "a file per project"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The errors are shown, never sent back to the model.
#[test]
fn errors_are_not_messages() {
    let conversation = Conversation {
        id: 1,
        title: String::new(),
        provider: None,
        model: None,
        turns: vec![Turn::user("a"), Turn::error("failed"), Turn::assistant("b")],
        usage: None,
    };
    let messages = conversation.messages();
    assert_eq!(messages.len(), 2);
    assert_eq!(messages[1].content, "b");
}

#[test]
fn titles_come_from_the_first_message() {
    assert_eq!(
        title_from("  \n```rust\nHow do I parse JSON in Rust?\n"),
        "How do I parse JSON in Rust?"
    );
    let long = "word ".repeat(30);
    let title = title_from(&long);
    assert!(title.ends_with('…'));
    assert!(title.chars().count() <= 61);
}

#[test]
fn deleting_shows_the_next_conversation() {
    let mut store = Store::default();
    let a = store.create(None, None);
    let b = store.create(None, None);
    let c = store.create(None, None);
    // c, b, a: c is shown.
    store.delete(c);
    assert_eq!(store.active, Some(b));
    store.rename(b, "  Named  ");
    assert_eq!(store.get(b).unwrap().title, "Named");
    store.active = Some(a);
    store.delete(a);
    assert_eq!(store.active, Some(b), "the last one when the last went");
    store.delete(b);
    assert_eq!(store.active, None);
}
