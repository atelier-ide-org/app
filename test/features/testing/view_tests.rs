use super::*;

fn places(line: &str) -> Option<(String, String)> {
    let found = PLACE.captures(line)?;
    Some((found[1].to_string(), found[2].to_string()))
}

#[test]
fn the_output_names_places() {
    let of = |line: &str| places(line).map(|(file, line)| format!("{file}|{line}"));
    assert_eq!(
        of(r"thread 'x' panicked at src\app.rs:12:4:").as_deref(),
        Some(r"src\app.rs|12")
    );
    assert_eq!(
        of(r"    at Object.toBe (C:\app\je\a.test.js:4:38)").as_deref(),
        Some(r"C:\app\je\a.test.js|4")
    );
    assert_eq!(
        of(" ❯ vi/a.test.ts:4:38").as_deref(),
        Some("vi/a.test.ts|4")
    );
    assert_eq!(
        of(r"tests\test_a.py:7: AssertionError").as_deref(),
        Some(r"tests\test_a.py|7")
    );
    assert_eq!(of("12:30:00 all is well"), None);
}

#[test]
fn node_names_its_files_as_addresses() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let file = root.join("src").join("main.rs");
    let slash = if cfg!(windows) { "/" } else { "" };
    let line = format!(
        "  at x (file://{slash}{}:5:31)",
        file.to_string_lossy().replace('\\', "/")
    );
    let (name, number) = places(&line).expect("a place");
    assert_eq!(number, "5");
    assert_eq!(locate(&name, Path::new("x"), Path::new("y")), Some(file));
    assert_eq!(
        locate("Cargo.toml", Path::new("nowhere"), root),
        Some(root.join("Cargo.toml"))
    );
    assert_eq!(locate("none.rs", root, root), None);
}
