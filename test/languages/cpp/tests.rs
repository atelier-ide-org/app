use super::*;

#[test]
fn handles_c_and_cpp_with_their_language_ids() {
    let language = CppLanguage;
    assert!(language.handles("c") && language.handles("cpp"));
    assert!(!language.handles("go"));
    assert_eq!(language.language_id_for("c"), "c");
    assert_eq!(language.language_id_for("cpp"), "cpp");
}

#[test]
fn downloads_the_clangd_release_of_the_system() {
    let windows = server::archive("windows", "x86_64").unwrap();
    assert!(windows.url.ends_with("/clangd-windows-23.1.0.zip"));
    assert_eq!(windows.sha256.len(), 64);
    assert!(server::archive("macos", "aarch64").is_some());
    assert!(server::archive("linux", "aarch64").is_none());
}

#[test]
fn a_cmake_project_without_compile_commands_is_told_so() {
    let root = std::env::temp_dir().join(format!("atelier-cpp-{}", std::process::id()));
    std::fs::create_dir_all(root.join("build")).unwrap();
    assert!(!server::missing_compile_commands(&root));
    std::fs::write(root.join("CMakeLists.txt"), "project(x)\n").unwrap();
    assert!(server::missing_compile_commands(&root));
    std::fs::write(root.join("build").join("compile_commands.json"), "[]").unwrap();
    assert!(!server::missing_compile_commands(&root));
    let _ = std::fs::remove_dir_all(&root);
    assert_eq!(
        server::cmake_args().join(" "),
        "-S . -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON"
    );
}
