use super::*;

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-debugger-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn filter(id: &str, default: bool) -> Filter {
    Filter {
        id: id.into(),
        label: id.to_uppercase(),
        default,
    }
}

#[test]
fn watches_are_added_edited_and_removed() {
    let mut settings = Settings::default();
    settings.add_watch(" x + 1 ");
    settings.add_watch("y");
    // Empty, or already there: not added.
    settings.add_watch("  ");
    settings.add_watch("y");
    assert_eq!(settings.watches(), ["x + 1", "y"]);
    settings.edit_watch(0, "x + 2");
    assert_eq!(settings.watches(), ["x + 2", "y"]);
    // Emptied, it goes.
    settings.edit_watch(0, "");
    assert_eq!(settings.watches(), ["y"]);
    settings.remove_watch(5);
    settings.remove_watch(0);
    assert!(settings.watches().is_empty());
}

#[test]
fn the_exceptions_are_those_of_the_adapter_until_chosen() {
    let mut settings = Settings::default();
    settings.learn(
        "debugpy",
        vec![filter("raised", false), filter("uncaught", true)],
    );
    assert_eq!(settings.exceptions()["debugpy"].on(), ["uncaught"]);
    // Nothing chosen: the adapter does as it likes.
    assert!(settings.chosen().is_empty());
    settings.set_exception("debugpy", "raised", true);
    assert_eq!(
        settings.chosen()["debugpy"],
        ["raised".to_string(), "uncaught".to_string()]
    );
    settings.set_exception("debugpy", "uncaught", false);
    assert_eq!(settings.chosen()["debugpy"], ["raised".to_string()]);
    // An adapter that never told its filters is not chosen for.
    settings.set_exception("codelldb", "rust_panic", true);
    assert!(!settings.chosen().contains_key("codelldb"));
}

#[test]
fn the_settings_are_kept_for_their_project() {
    let base = folder("kept");
    let root = Path::new("/p");
    let mut settings = Settings::load(&base, root);
    settings.add_watch("total");
    settings.learn(
        "pwa-node",
        vec![filter("all", false), filter("uncaught", false)],
    );
    settings.set_exception("pwa-node", "all", true);

    let again = Settings::load(&base, root);
    assert_eq!(again.watches(), ["total"]);
    assert_eq!(again.chosen()["pwa-node"], ["all".to_string()]);
    assert_eq!(again.exceptions()["pwa-node"].filters.len(), 2);
    assert!(Settings::load(&base, Path::new("/q")).watches().is_empty());
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn muting_the_breakpoints_is_kept() {
    let base = folder("muted");
    let root = Path::new("/p");
    let mut settings = Settings::load(&base, root);
    assert!(!settings.muted());
    settings.set_muted(true);
    assert!(Settings::load(&base, root).muted());
    settings.set_muted(false);
    assert!(!Settings::load(&base, root).muted());
    let _ = fs::remove_dir_all(&base);
}
