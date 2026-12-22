use super::*;

#[test]
fn a_path_to_a_built_program_is_debugged_natively() {
    let dir = std::env::temp_dir().join(format!("atelier-native-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("build")).unwrap();
    let name = if cfg!(windows) { "app.exe" } else { "app" };
    std::fs::write(dir.join("build").join(name), [0x7f, b'E', b'L', b'F']).unwrap();
    std::fs::write(dir.join("gradlew"), "#!/bin/sh\n").unwrap();
    std::fs::write(dir.join("run.sh"), "echo\n").unwrap();
    let program = format!("./build/{name}");
    assert_eq!(
        executable(&program, &dir),
        Some(modules::normalize(&dir.join("build").join(name)))
    );
    // A name of the PATH, a script, a missing file: not a program of the project.
    assert_eq!(executable(name, &dir), None);
    assert_eq!(executable("./gradlew", &dir), None);
    assert_eq!(executable("./run.sh", &dir), None);
    assert_eq!(executable("./build/missing", &dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn launches_with_codelldb() {
    let arguments = launch(
        "app",
        Path::new("/p/app"),
        &["-v".into()],
        Path::new("/p"),
        serde_json::json!({}),
    );
    assert_eq!(arguments["type"], "lldb");
    assert_eq!(arguments["sourceLanguages"][0], "cpp");
    assert_eq!(arguments["args"][0], "-v");
}
