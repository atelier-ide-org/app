use super::*;

fn combo(text: &str) -> Combo {
    Combo::parse(text).unwrap_or_else(|| panic!("{text} is a combination"))
}

fn entry(id: &str, keys: &'static str) -> Entry {
    Entry {
        id: id.to_string(),
        label: id.to_string(),
        keys,
    }
}

#[test]
fn combinations_read_and_write_as_intellij_names_them() {
    let c = combo("Ctrl+Shift+F");
    assert!(c.ctrl && c.shift && !c.alt);
    assert_eq!(c.key, Key::F);
    // The modifiers in any order and case, written back in the order of IntelliJ.
    assert_eq!(combo("shift+alt+ctrl+s").to_string(), "Ctrl+Alt+Shift+S");
    assert_eq!(combo("Maj+F6").to_string(), "Shift+F6");
    for text in [
        "Alt+F12",
        "Ctrl+`",
        "Ctrl+Alt+Left",
        "F3",
        "Esc",
        "Ctrl+Del",
        "Alt+1",
        "Ctrl+Plus",
        "Ctrl+-",
        "Ctrl+Comma",
        "Alt+Insert",
    ] {
        assert_eq!(combo(text).to_string(), text);
    }
    assert_eq!(combo("Ctrl+o"), combo("Ctrl+O"));
    for wrong in ["", "Ctrl+", "Hyper+K", "Ctrl+NoSuchKey", "Ctrl++"] {
        assert_eq!(Combo::parse(wrong), None, "{wrong}");
    }
}

#[test]
fn lists_hold_several_combinations() {
    assert_eq!(
        parse_list("Shift+F10, F5"),
        vec![combo("Shift+F10"), combo("F5")]
    );
    assert!(parse_list("").is_empty());
    // What is not a combination is left out.
    assert_eq!(parse_list("F5, nonsense"), vec![combo("F5")]);
}

#[test]
fn a_modifier_alone_is_no_combination() {
    assert_eq!(Combo::of(Key::ShiftLeft, Modifiers::SHIFT), None);
    assert_eq!(Combo::of(Key::ControlRight, Modifiers::COMMAND), None);
    assert_eq!(
        Combo::of(Key::K, Modifiers::CTRL | Modifiers::SHIFT),
        Some(combo("Ctrl+Shift+K"))
    );
}

#[test]
fn overrides_change_the_default_bindings() {
    let mut keymap = Overrides::default();
    assert_eq!(keymap.keymap(), INTELLIJ_WINDOWS);
    assert_eq!(keymap.effective("run.run", "Shift+F10, F5").len(), 2);
    keymap.remove("run.run", "Shift+F10, F5", combo("F5"));
    assert_eq!(
        keymap.effective("run.run", "Shift+F10, F5"),
        vec![combo("Shift+F10")]
    );
    assert!(keymap.is_modified("run.run"));
    keymap.add("run.run", "Shift+F10, F5", combo("Ctrl+R"));
    keymap.add("run.run", "Shift+F10, F5", combo("Ctrl+R"));
    assert_eq!(
        keymap.effective("run.run", "Shift+F10, F5"),
        vec![combo("Shift+F10"), combo("Ctrl+R")]
    );
    // Every shortcut removed: the action has none, which is a change too.
    keymap.remove("file.open", "Ctrl+O", combo("Ctrl+O"));
    assert!(keymap.effective("file.open", "Ctrl+O").is_empty());
    assert!(keymap.is_modified("file.open"));
    keymap.reset("run.run");
    assert_eq!(keymap.effective("run.run", "Shift+F10, F5").len(), 2);
    keymap.reset_all();
    assert!(keymap.bindings.is_empty());
}

#[test]
fn back_to_the_default_bindings_is_no_change() {
    let mut keymap = Overrides::default();
    keymap.remove("file.save", "Ctrl+S", combo("Ctrl+S"));
    keymap.add("file.save", "Ctrl+S", combo("Ctrl+S"));
    assert!(!keymap.is_modified("file.save"));
    assert_eq!(keymap, Overrides::default());
}

#[test]
fn conflicts_name_the_other_actions() {
    let entries = [
        entry("file.open", "Ctrl+O"),
        entry("code.override", ""),
        entry("git.commit", "Ctrl+K"),
    ];
    let mut keymap = Overrides::default();
    let others: Vec<&str> = conflicts(&entries, &keymap, "code.override", combo("Ctrl+O"))
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(others, ["file.open"]);
    // Not with itself, nor with a combination no one has.
    assert!(conflicts(&entries, &keymap, "file.open", combo("Ctrl+O")).is_empty());
    assert!(conflicts(&entries, &keymap, "file.open", combo("Ctrl+Shift+O")).is_empty());
    // The bindings of the user count, not the default ones.
    keymap.remove("file.open", "Ctrl+O", combo("Ctrl+O"));
    keymap.add("git.commit", "Ctrl+K", combo("Ctrl+O"));
    let others: Vec<&str> = conflicts(&entries, &keymap, "code.override", combo("Ctrl+O"))
        .iter()
        .map(|e| e.id.as_str())
        .collect();
    assert_eq!(others, ["git.commit"]);
}

#[test]
fn overrides_survive_the_settings_file() {
    let mut keymap = Overrides::default();
    keymap.add("git.commit", "Ctrl+K", combo("Alt+Shift+C"));
    keymap.remove("file.open", "Ctrl+O", combo("Ctrl+O"));
    let text = serde_json::to_string(&keymap).unwrap();
    let back: Overrides = serde_json::from_str(&text).unwrap();
    assert_eq!(back, keymap);
    assert_eq!(
        back.effective("git.commit", "Ctrl+K"),
        vec![combo("Ctrl+K"), combo("Alt+Shift+C")]
    );
    // Settings written before the keymap, or by hand, still read.
    let old: Overrides = serde_json::from_str("{}").unwrap();
    assert_eq!(old, Overrides::default());
    let by_hand: Overrides =
        serde_json::from_str(r#"{"bindings": {"file.save": ["ctrl+alt+s", "oops"]}}"#).unwrap();
    assert_eq!(
        by_hand.effective("file.save", "Ctrl+S"),
        vec![combo("Ctrl+Alt+S")]
    );
}

fn press(key: Key, modifiers: Modifiers) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn a_press_matches_its_modifiers_exactly() {
    let mut events = vec![press(Key::F8, Modifiers::SHIFT)];
    // F8 alone is not Shift+F8.
    assert!(!consume(&mut events, combo("F8")));
    assert!(consume(&mut events, combo("Shift+F8")));
    assert!(events.is_empty());
    let mut events = vec![press(Key::S, Modifiers::COMMAND | Modifiers::SHIFT)];
    assert!(!consume(&mut events, combo("Ctrl+S")));
    assert!(consume(&mut events, combo("Ctrl+Shift+S")));
    // A release is no press.
    let mut events = vec![Event::Key {
        key: Key::K,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::COMMAND,
    }];
    assert!(!consume(&mut events, combo("Ctrl+K")));
    assert_eq!(events.len(), 1);
}

#[test]
fn every_action_has_a_unique_id_and_valid_defaults() {
    let mut ids = std::collections::BTreeSet::new();
    for action in ACTIONS {
        assert!(ids.insert(action.id), "{} twice", action.id);
        for keys in action.keys.split(',').filter(|k| !k.trim().is_empty()) {
            assert!(Combo::parse(keys).is_some(), "{}: {keys}", action.id);
        }
    }
    // No two actions share a default combination, but for those that IntelliJ gives the same key
    // in places that never meet: F6 moves in the editor and in the Commit tool window.
    const IN_OTHER_PLACES: [(&str, &str); 1] = [("refactor.move", "git.move_to_changelist")];
    let mut seen = std::collections::BTreeMap::new();
    for action in ACTIONS {
        for combo in parse_list(action.keys) {
            if let Some(other) = seen.insert(combo.to_string(), action.id) {
                assert!(
                    IN_OTHER_PLACES.contains(&(other, action.id)),
                    "{combo} is both {other} and {}",
                    action.id
                );
            }
        }
    }
    for (plugin, command, action) in COMMANDS {
        assert!(
            command_action(plugin, command) == Some(action),
            "{plugin} {command}"
        );
    }
}

#[test]
fn meta_is_the_other_control_key() {
    let c = combo("Meta+Shift+R");
    assert!(c.meta && c.shift && !c.ctrl);
    assert_eq!(c.to_string(), "Meta+Shift+R");
    assert_eq!(combo("ctrl+meta+g").to_string(), "Ctrl+Meta+G");
    assert_eq!(combo("Super+K"), combo("Meta+K"));
    assert_ne!(combo("Meta+K"), combo("Ctrl+K"));
}

#[test]
fn each_keymap_gives_its_own_defaults() {
    // IntelliJ for Windows and Linux: those of the actions.
    assert_eq!(
        default_in(INTELLIJ_WINDOWS, "navigate.file"),
        "Ctrl+Shift+N"
    );
    assert_eq!(default_in(INTELLIJ_WINDOWS, "editor.duplicate"), "Ctrl+D");
    assert_eq!(default_in(INTELLIJ_WINDOWS, "editor.delete_line"), "Ctrl+Y");
    // VS Code.
    for (id, keys) in [
        ("navigate.file", "Ctrl+P"),
        ("navigate.find_action", "Ctrl+Shift+P, F1"),
        ("code.declaration", "F12"),
        ("code.usages", "Shift+F12"),
        ("code.rename", "F2"),
        ("editor.delete_line", "Ctrl+Shift+K"),
        ("editor.move_line_up", "Alt+Up"),
        ("editor.add_next_occurrence", "Ctrl+D"),
        ("editor.comment", "Ctrl+/"),
        ("window.terminal", "Ctrl+`"),
        ("window.project", "Ctrl+B, Ctrl+Shift+E"),
    ] {
        assert_eq!(default_in(VSCODE, id), keys, "{id}");
    }
    // What a keymap does not name keeps the binding of IntelliJ.
    assert_eq!(default_in(VSCODE, "find.find"), "Ctrl+F");
    // macOS: Ctrl is Cmd, Meta is Ctrl.
    assert_eq!(default_in(INTELLIJ_MACOS, "navigate.line"), "Ctrl+L");
    assert_eq!(default_in(INTELLIJ_MACOS, "debug.debug"), "Meta+D");
    // Eclipse.
    assert_eq!(default_in(ECLIPSE, "navigate.file"), "Ctrl+Shift+R");
    assert_eq!(default_in(ECLIPSE, "editor.delete_line"), "Ctrl+D");
    // An unknown keymap is IntelliJ's.
    assert_eq!(default_in("nonsense", "navigate.file"), "Ctrl+Shift+N");
    // The entries of Settings > Keymap show the defaults of the keymap chosen there.
    let entries = entries(VSCODE);
    let file = entries.iter().find(|e| e.id == "navigate.file").unwrap();
    assert_eq!(file.keys, "Ctrl+P");
}

#[test]
fn the_tables_name_known_actions_with_valid_keys_and_no_conflict() {
    for (keymap, _) in KEYMAPS {
        let mut seen = std::collections::HashMap::new();
        for (id, keys) in table(keymap) {
            assert!(
                id.starts_with("window.") || ACTIONS.iter().any(|a| a.id == *id),
                "{keymap}: {id}"
            );
            for keys in keys.split(',').filter(|k| !k.trim().is_empty()) {
                assert!(Combo::parse(keys).is_some(), "{keymap} {id}: {keys}");
            }
        }
        for action in ACTIONS {
            for combo in parse_list(default_in(keymap, action.id)) {
                if let Some(other) = seen.insert(combo, action.id) {
                    // F5 starts the debugger in VS Code, and resumes it once stopped; F6 moves in
                    // the editor and in the Commit tool window; the keys of the Interactive Rebase
                    // dialog are read only while it is open.
                    let both = [other, action.id];
                    let shared = |a, b| both.contains(&a) && both.contains(&b);
                    assert!(
                        shared("debug.debug", "debug.resume")
                            || shared("refactor.move", "git.move_to_changelist")
                            || both.iter().any(|id| id.starts_with("git.rebase_")),
                        "{keymap}: {combo} is both {other} and {}",
                        action.id
                    );
                }
            }
        }
    }
}

#[test]
fn the_changes_of_the_user_stay_with_their_keymap() {
    let mut keymap = Overrides::default();
    keymap.add("file.save", "Ctrl+S", combo("Alt+S"));
    keymap.choose(VSCODE);
    assert_eq!(keymap.keymap(), VSCODE);
    // VS Code has none of them.
    assert!(keymap.bindings.is_empty());
    keymap.remove("editor.delete_line", "Ctrl+Shift+K", combo("Ctrl+Shift+K"));
    assert!(keymap.is_modified("editor.delete_line"));
    // Back to IntelliJ: its change comes back, the one of VS Code is kept aside.
    keymap.choose(INTELLIJ_WINDOWS);
    assert_eq!(keymap.keymap, "");
    assert_eq!(
        keymap.effective("file.save", "Ctrl+S"),
        vec![combo("Ctrl+S"), combo("Alt+S")]
    );
    assert!(!keymap.is_modified("editor.delete_line"));
    let text = serde_json::to_string(&keymap).unwrap();
    let back: Overrides = serde_json::from_str(&text).unwrap();
    assert_eq!(back, keymap);
    keymap.choose(VSCODE);
    assert!(
        keymap
            .effective("editor.delete_line", "Ctrl+Shift+K")
            .is_empty()
    );
    // The same keymap again changes nothing.
    let before = keymap.clone();
    keymap.choose(VSCODE);
    assert_eq!(keymap, before);
}

#[test]
fn the_commands_of_the_editor_are_actions() {
    for id in [
        "editor.duplicate",
        "editor.delete_line",
        "editor.move_line_up",
        "editor.comment",
        "editor.extend_selection",
        "editor.add_next_occurrence",
        "code.completion",
        "code.declaration",
    ] {
        assert!(ACTIONS.iter().any(|a| a.id == id), "{id}");
    }
    // Pressed as the keymap says: Ctrl+D duplicates, Ctrl+Shift+D does not.
    let overrides = Overrides::default();
    let keys = default_in(INTELLIJ_WINDOWS, "editor.duplicate");
    let pressed = |modifiers| {
        Combo::of(Key::D, modifiers)
            .is_some_and(|c| overrides.effective("editor.duplicate", keys).contains(&c))
    };
    assert!(pressed(Modifiers::COMMAND));
    assert!(!pressed(Modifiers::COMMAND | Modifiers::SHIFT));
}
