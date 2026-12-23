use super::*;
use crate::languages::json::{Json, Registry};
use crate::languages::{DocRef, Provider};
use crate::plugins::builtins::node::PACKAGE_SCHEMA;
use std::sync::atomic::AtomicUsize;

const CATALOG: &str = r#"{"schemas": [
    {"name": "Demo", "url": "https://example.test/demo.json", "fileMatch": ["demo.config.json", "!skip/demo.config.json"]},
    {"name": "Workflow", "url": "https://example.test/wf.json", "fileMatch": ["**/.github/workflows/*.yml"]},
    {"name": "Everything", "url": "https://example.test/all.json", "fileMatch": ["*.json"]},
    {"name": "Package", "url": "https://example.test/package.json", "fileMatch": ["package.json"]},
    {"name": "No files", "url": "https://example.test/none.json"},
    {"url": "https://example.test/nameless.json", "fileMatch": ["x.json"]}
]}"#;

const DEMO: &str = r#"{"type": "object", "properties": {"port": {"type": "number"}}}"#;

/// A folder of its own for a test.
fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-store-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    dir
}

/// A store whose downloads answer from the texts above, counting them.
fn store(dir: &Path) -> (Arc<Store>, Arc<AtomicUsize>) {
    let count = Arc::new(AtomicUsize::new(0));
    let counted = count.clone();
    let fetcher: Fetcher = Arc::new(move |url: &str| {
        counted.fetch_add(1, Ordering::SeqCst);
        match url {
            CATALOG_URL => Ok(CATALOG.to_string()),
            "https://example.test/demo.json" => Ok(DEMO.to_string()),
            _ => Err("not found".to_string()),
        }
    });
    (Arc::new(Store::blocking(dir.to_path_buf(), fetcher)), count)
}

#[test]
fn the_catalog_keeps_the_entries_with_files() {
    let entries = parse_catalog(CATALOG);
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Demo", "Workflow", "Everything", "Package"]);
    assert_eq!(entries[0].file_match.len(), 2);
    assert!(parse_catalog("not json").is_empty());
}

#[test]
fn file_patterns_match_names_and_ends_of_paths() {
    assert!(matches("package.json", Path::new("/p/web/package.json")));
    assert!(!matches("package.json", Path::new("/p/web/package.json5")));
    assert!(matches("tsconfig*.json", Path::new("tsconfig.build.json")));
    assert!(matches("?eslintrc", Path::new("a/.eslintrc")));
    assert!(matches(
        "**/.github/workflows/*.yml",
        Path::new("/repo/.github/workflows/ci.yml")
    ));
    assert!(matches(
        ".github/workflows/*.yml",
        Path::new("/repo/.github/workflows/ci.yml")
    ));
    assert!(!matches(
        ".github/workflows/*.yml",
        Path::new("/repo/.github/ci.yml")
    ));
    assert!(matches(
        "**/conf/**/app.json",
        Path::new("/r/conf/a/b/app.json")
    ));
    assert!(matches(
        "**/conf/**/app.json",
        Path::new("/r/conf/app.json")
    ));
    assert!(!matches(
        "**/conf/**/app.json",
        Path::new("/r/other/app.json")
    ));
}

#[test]
fn the_first_entry_that_takes_a_file_is_its_schema() {
    let catalog = parse_catalog(CATALOG);
    let name = |path: &str| entry_for(&catalog, Path::new(path)).map(|e| e.name.clone());
    assert_eq!(name("/p/demo.config.json").as_deref(), Some("Demo"));
    // Excluded by `!`.
    assert_eq!(name("/p/skip/demo.config.json"), None);
    assert_eq!(
        name("/p/.github/workflows/a.yml").as_deref(),
        Some("Workflow")
    );
    // `*.json` would take every file: it is left out.
    assert_eq!(name("/p/data.json"), None);
}

#[test]
fn a_download_is_fresh_for_a_week() {
    let now = SystemTime::now();
    assert!(is_fresh(now, now));
    assert!(is_fresh(now - Duration::from_secs(6 * 24 * 3600), now));
    assert!(!is_fresh(now - Duration::from_secs(8 * 24 * 3600), now));
    // A date to come: the clock was set back.
    assert!(is_fresh(now + Duration::from_secs(3600), now));
}

#[test]
fn the_catalog_and_the_schemas_are_downloaded_once_and_kept() {
    let dir = folder("kept");
    let (first, count) = store(&dir);
    let entry = first.entry_for(Path::new("/p/demo.config.json")).unwrap();
    assert_eq!(entry.name, "Demo");
    assert!(first.schema(&entry.url).is_some());
    assert_eq!(count.load(Ordering::SeqCst), 2);
    // Asked again: from memory.
    assert!(first.schema(&entry.url).is_some());
    assert_eq!(count.load(Ordering::SeqCst), 2);
    // An address that fails is not asked again in the session.
    assert!(first.schema("https://example.test/missing.json").is_none());
    assert!(first.schema("https://example.test/missing.json").is_none());
    assert_eq!(count.load(Ordering::SeqCst), 3);
    // Another session reads them from the disk: they are fresh, nothing is downloaded.
    let (second, count) = store(&dir);
    assert!(second.entry_for(Path::new("/p/demo.config.json")).is_some());
    assert!(second.schema("https://example.test/demo.json").is_some());
    assert_eq!(count.load(Ordering::SeqCst), 0);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn offline_or_off_there_is_no_schema() {
    let dir = folder("offline");
    let fetcher: Fetcher = Arc::new(|_: &str| Err("offline".to_string()));
    let offline = Arc::new(Store::blocking(dir.clone(), fetcher));
    assert!(offline.catalog().is_none());
    assert!(offline.schema("https://example.test/demo.json").is_none());
    let (off, count) = store(&dir);
    off.enabled.store(false, Ordering::Relaxed);
    assert!(off.catalog().is_none());
    assert!(off.schema("https://example.test/demo.json").is_none());
    assert_eq!(count.load(Ordering::SeqCst), 0);
    let _ = fs::remove_dir_all(&dir);
}

fn problems(json: &mut Json, path: &Path, text: &str) -> usize {
    let doc = DocRef {
        key: 7,
        path: Some(path.to_path_buf()),
        language: "json".into(),
    };
    json.update(&doc, text, 1);
    json.diagnostics(7).len()
}

#[test]
fn files_are_checked_with_the_schemas_of_the_catalog() {
    let dir = folder("checked");
    let (kept, _) = store(&dir);
    let registry = Registry::default();
    registry.set(PACKAGE_SCHEMA.iter().collect());
    let mut json = Json::with_store(registry, kept.clone());
    let file = Path::new("/p/demo.config.json");
    assert_eq!(problems(&mut json, file, "{\"port\": \"x\"}"), 1);
    assert_eq!(kept.used(file).as_deref(), Some("Demo"));
    // The schema of a plugin comes before the catalog's.
    let package = Path::new("/p/package.json");
    assert_eq!(problems(&mut json, package, "{\"private\": \"yes\"}"), 1);
    assert_ne!(kept.used(package).as_deref(), Some("Package"));
    // No schema chosen for the file: nothing to check against.
    kept.choose(file, Some(Choice::Nothing));
    assert_eq!(problems(&mut json, file, "{\"port\": \"x\"}"), 0);
    // Another one chosen.
    let other = Path::new("/p/other.json");
    kept.choose(
        other,
        Some(Choice::Url {
            name: "Demo".into(),
            url: "https://example.test/demo.json".into(),
        }),
    );
    assert_eq!(problems(&mut json, other, "{\"port\": \"x\"}"), 1);
    // The choices are kept for the next session.
    let (again, _) = store(&dir);
    assert_eq!(again.choice(file), Some(Choice::Nothing));
    kept.choose(file, None);
    assert_eq!(kept.choice(file), None);
    let _ = fs::remove_dir_all(&dir);
}
