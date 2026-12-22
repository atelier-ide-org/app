use super::*;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-http-env-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn values(pairs: &[(&str, &str)]) -> Values {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn an_environment_file_gives_its_values_as_text() {
    let text = r#"{
        "dev": {"host": "localhost", "port": 8080, "debug": true, "tags": ["a"], "none": null},
        "prod": {"host": "example.com"}
    }"#;
    let all = parse(text).unwrap();
    assert_eq!(
        all["dev"],
        values(&[
            ("host", "localhost"),
            ("port", "8080"),
            ("debug", "true"),
            ("tags", "[\"a\"]"),
            ("none", ""),
        ])
    );
    assert_eq!(all["prod"], values(&[("host", "example.com")]));
    // With the mark of order of Windows editors.
    assert!(parse("\u{feff}{\"a\": {}}").is_ok());
}

#[test]
fn what_is_not_an_object_of_environments_is_an_error() {
    assert!(parse("not json").is_err());
    assert!(parse("[1, 2]").is_err());
    assert!(parse(r#"{"dev": "localhost"}"#).is_err());
}

#[test]
fn shared_values_go_to_every_environment_that_has_not_its_own() {
    let mut all = parse(
        r#"{"$shared": {"version": "v1", "host": "shared"}, "dev": {"host": "localhost"}, "prod": {}}"#,
    )
    .unwrap();
    share(&mut all);
    assert_eq!(all.len(), 2, "$shared is no environment");
    assert_eq!(
        all["dev"],
        values(&[("host", "localhost"), ("version", "v1")])
    );
    assert_eq!(
        all["prod"],
        values(&[("host", "shared"), ("version", "v1")])
    );
}

#[test]
fn the_private_file_wins_over_the_public_one() {
    let dir = temp_dir("private");
    std::fs::write(
        dir.join(PUBLIC),
        r#"{"dev": {"host": "localhost", "token": "public"}, "prod": {"host": "example.com"}}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join(PRIVATE),
        r#"{"dev": {"token": "secret"}, "$shared": {"user": "me"}}"#,
    )
    .unwrap();
    let environments = load(&dir, &dir);
    assert!(environments.errors.is_empty(), "{:?}", environments.errors);
    assert_eq!(environments.names(), ["dev", "prod"]);
    assert_eq!(
        environments.values(Some("dev")),
        values(&[("host", "localhost"), ("token", "secret"), ("user", "me")])
    );
    assert_eq!(
        environments.values(Some("prod")),
        values(&[("host", "example.com"), ("user", "me")])
    );
    assert!(environments.values(None).is_empty());
    assert!(environments.values(Some("missing")).is_empty());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_files_are_looked_for_up_to_the_project_only() {
    let outside = temp_dir("up");
    let root = outside.join("project");
    let folder = root.join("api").join("users");
    std::fs::create_dir_all(&folder).unwrap();
    // Above the project: not read.
    std::fs::write(outside.join(PRIVATE), r#"{"dev": {"token": "outside"}}"#).unwrap();
    std::fs::write(root.join(PUBLIC), r#"{"dev": {"host": "root"}}"#).unwrap();
    std::fs::write(root.join("api").join(PUBLIC), r#"{"dev": {"host": "api"}}"#).unwrap();
    let [public, private] = find(&folder, &root);
    assert_eq!(public, Some(root.join("api").join(PUBLIC)), "the nearest");
    assert_eq!(private, None);
    let environments = load(&folder, &root);
    assert_eq!(environments.values(Some("dev")), values(&[("host", "api")]));
    std::fs::remove_dir_all(&outside).unwrap();
}

#[test]
fn a_broken_file_is_reported_and_the_other_still_read() {
    let dir = temp_dir("broken");
    std::fs::write(dir.join(PUBLIC), r#"{"dev": {"host": "localhost"}}"#).unwrap();
    std::fs::write(dir.join(PRIVATE), "{ broken").unwrap();
    let environments = load(&dir, &dir);
    assert_eq!(environments.errors.len(), 1);
    assert!(environments.errors[0].starts_with(PRIVATE));
    assert_eq!(
        environments.values(Some("dev")),
        values(&[("host", "localhost")])
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_file_that_appears_makes_them_stale() {
    let dir = temp_dir("stale");
    let environments = load(&dir, &dir);
    assert!(environments.all.is_empty());
    assert!(!environments.stale(&dir, &dir));
    std::fs::write(dir.join(PUBLIC), r#"{"dev": {}}"#).unwrap();
    assert!(environments.stale(&dir, &dir));
    let environments = load(&dir, &dir);
    assert!(!environments.stale(&dir, &dir));
    std::fs::remove_file(dir.join(PUBLIC)).unwrap();
    assert!(environments.stale(&dir, &dir));
    std::fs::remove_dir_all(&dir).unwrap();
}
