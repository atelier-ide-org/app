use super::*;

#[test]
fn java_versions_are_read_old_and_new() {
    assert_eq!(
        major_version("openjdk version \"21.0.2\" 2024-01-16"),
        Some(21)
    );
    assert_eq!(major_version("java version \"1.8.0_202\""), Some(8));
    assert_eq!(major_version("openjdk version \"25-ea\""), Some(25));
    assert_eq!(major_version("nothing"), None);
}

#[test]
fn jdtls_starts_from_its_launcher_with_a_folder_per_project() {
    let dir = Path::new("/opt/jdtls");
    let jar = dir.join("plugins/org.eclipse.equinox.launcher_1.6.900.jar");
    let args = arguments(dir, &jar, Path::new("/work/shop"));
    let at = |flag: &str| args.iter().position(|a| a == flag).unwrap();
    assert_eq!(args[at("-jar") + 1], jar.to_string_lossy());
    assert!(args[at("-configuration") + 1].contains("config_"));
    assert!(args[at("-data") + 1].contains("shop-"));
    let other = arguments(dir, &jar, Path::new("/work/other"));
    assert_ne!(args.last(), other.last(), "each project has its own data");
}

/// With the real jdtls (a JDK 21 or later; jdtls in the folder of the IDE, or in
/// `ATELIER_LSP_DIR`; java-debug is downloaded): `cargo test -- --ignored the_editor_s_jdtls`.
#[test]
#[ignore]
fn the_editor_s_jdtls_without_java_debug_is_replaced_by_one_with_it() {
    let root = std::env::temp_dir().join(format!("atelier-java-restart-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(
        root.join("Main.java"),
        "class Main { public static void main(String[] a) {} }",
    )
    .unwrap();
    let repaint: Repaint = Arc::new(|| {});
    register(&root, repaint.clone());
    // The editor started jdtls before java-debug was there.
    let mut launch = find(&root).expect("jdtls installed");
    launch.options = serde_json::json!({});
    let editor = Client::start(&launch, &root, repaint.clone()).unwrap();
    running(&root, |r| {
        r.client = Arc::downgrade(&editor);
        r.generation += 1;
        r.debugger = false;
    });
    wait_ready(&editor).unwrap();

    let steps = Mutex::new(Vec::new());
    let server = debug_server(&root, &|step| steps.lock().unwrap().push(step)).unwrap();
    assert!(steps.lock().unwrap().contains(&Step::Restarting));
    assert!(server.own, "the editor has shown it no document");
    assert!(!Arc::ptr_eq(&server.client, &editor));
    assert!(editor.exited(), "the old one ended");
    let port = server.client.execute_blocking(
        "vscode.java.startDebugSession",
        serde_json::json!([]),
        Duration::from_secs(120),
    );
    assert!(port.unwrap().as_u64().is_some_and(|p| p > 0));

    // The editor, looking for its server again, gets this one.
    let taken = start(&root, repaint).unwrap().unwrap();
    assert!(Arc::ptr_eq(&taken, &server.client));
    // And the debugger keeps using it.
    let again = debug_server(&root, &|_| {}).unwrap();
    assert!(Arc::ptr_eq(&again.client, &server.client));
    assert!(!again.own);
    drop((taken, again, server));
    let _ = std::fs::remove_dir_all(&root);
}
