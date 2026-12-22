use super::*;

fn labels(text: &str) -> Vec<String> {
    cargo::complete(text, text.len(), true)
        .map(|c| c.items.into_iter().map(|i| i.label).collect())
        .unwrap_or_default()
}

#[test]
fn the_keys_of_cargo_toml_are_completed_by_table() {
    let manifest = "[package]\nname = \"app\"\ned";
    let found = labels(manifest);
    assert!(found.contains(&"edition".to_string()), "{found:?}");
    let found = cargo::complete(manifest, manifest.len(), false).expect("keys");
    assert_eq!(found.from, manifest.len() - 2);
    assert_eq!(labels("[package]\nedition = \"20")[0], "2024");
    assert!(labels("[package]\n\n[profile.release]\n").contains(&"lto".to_string()));
    assert!(
        labels("[package]\n[dependencies]\nserde = { version = \"1\", fe")
            .contains(&"features".to_string())
    );
    let tables = labels("[package]\n[dep");
    assert!(
        tables.contains(&"dev-dependencies".to_string()),
        "{tables:?}"
    );
    assert!(labels("[package]\n[[b").contains(&"bin".to_string()));
    // Not a manifest of Cargo: taplo knows better.
    assert!(labels("[tool.poetry]\nna").is_empty());
}

#[test]
fn a_syntax_error_is_placed() {
    assert!(syntax_errors("a = 1\n[b]\nc = \"d\"\n").is_empty());
    let errors = syntax_errors("a = 1\nb = = 2\n");
    assert_eq!(errors.len(), 1);
    assert!(errors[0].range.start >= 6, "{errors:?}");
}

#[test]
fn taplo_is_told_the_schemas_of_the_known_files() {
    let told = server::associations();
    assert_eq!(told.len(), 4);
    let rule = regex::Regex::new(told[0]["rule"]["regex"].as_str().expect("rule")).expect("regex");
    assert!(rule.is_match("file:///c%3A/work/app/Cargo.toml"));
    assert!(!rule.is_match("file:///work/app/NotCargo.toml.bak"));
    let config = regex::Regex::new(server::SCHEMAS[3].0).expect("regex");
    assert!(config.is_match("file:///work/.cargo/config.toml"));
    assert!(server::asset("windows", "x86_64").is_some());
    assert!(server::asset("freebsd", "x86_64").is_none());
    assert_eq!(
        server::settings()["evenBetterToml"]["schema"]["associations"]
            .as_object()
            .map(|a| a.len()),
        Some(4)
    );
}
