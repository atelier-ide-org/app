use super::*;

fn folder(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("atelier-java-debug-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn jdtls_is_started_with_the_bundle_when_it_is_there() {
    let jar = Path::new("/data/debug/java/com.microsoft.java.debug.plugin-0.53.1.jar");
    let capabilities = json!({"moveRefactoringSupport": true});
    assert_eq!(
        options(Some(jar)),
        json!({"bundles": [jar.to_string_lossy()], "extendedClientCapabilities": capabilities})
    );
    // The Move dialog is there, with or without the bundle.
    assert_eq!(
        options(None),
        json!({"extendedClientCapabilities": capabilities})
    );
}

#[test]
fn a_file_that_is_not_the_known_jar_is_refused() {
    let dir = folder("refused");
    let error = store(&dir, b"not the jar").unwrap_err();
    assert!(error.contains(&name()), "{error}");
    assert_eq!(installed(&dir), None);
    assert!(
        std::fs::read_dir(&dir).map_or(true, |mut d| d.next().is_none()),
        "nothing is left"
    );
}

#[test]
fn the_checksum_is_the_sha256_of_the_file() {
    assert_eq!(
        sha256(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(SHA256.len(), 64);
}

/// With the network: `cargo test -- --ignored java_debug_is_downloaded`.
#[test]
#[ignore]
fn java_debug_is_downloaded_and_verified() {
    let dir = folder("download");
    let jar = install(&dir).expect("java-debug downloaded");
    assert_eq!(installed(&dir), Some(jar.clone()));
    assert_eq!(sha256(&std::fs::read(&jar).unwrap()), SHA256);
    assert_eq!(install(&dir), Ok(jar), "already there");
    let _ = std::fs::remove_dir_all(&dir);
}
