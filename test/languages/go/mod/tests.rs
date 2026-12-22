use super::*;

#[test]
fn reads_the_path_of_the_module() {
    assert_eq!(
        module_path("// comment\nmodule example.com/app\n\ngo 1.22\n"),
        Some("example.com/app")
    );
    assert_eq!(module_path("module \"quoted/mod\"\n"), Some("quoted/mod"));
    assert_eq!(module_path("modules x\n"), None);
}

#[test]
fn finds_the_module_of_a_file_and_of_a_project() {
    let root = std::env::temp_dir().join(format!("atelier-go-{}", std::process::id()));
    let module = root.join("svc");
    std::fs::create_dir_all(module.join("cmd")).unwrap();
    std::fs::write(module.join("go.mod"), "module x\n").unwrap();
    let file = module.join("cmd").join("main.go");
    assert_eq!(module_dir(&file, &root), Some(module.clone()));
    assert_eq!(modules(&root), vec![module.clone()]);
    assert_eq!(module_dir(&root.join("other.go"), &root), None);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn looks_where_go_install_puts_programs() {
    let home = Path::new("/home/me");
    assert_eq!(
        server::install_dirs(None, None, Some(home)),
        vec![home.join("go").join("bin")]
    );
    let dirs = server::install_dirs(Some("/gobin"), Some("/gopath"), Some(home));
    assert_eq!(
        dirs,
        vec![PathBuf::from("/gobin"), Path::new("/gopath").join("bin")]
    );
}

#[test]
fn tells_gopls_to_show_inlay_hints() {
    let launch = server::launch(PathBuf::from("gopls"));
    assert_eq!(launch.settings["gopls"]["hints"]["parameterNames"], true);
}
