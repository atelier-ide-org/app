use super::*;

#[test]
fn the_reports_of_coverage_are_known_by_their_names() {
    for name in [
        "lcov.info",
        "coverage/lcov.info",
        "x.lcov",
        "jacoco.xml",
        "coverage.xml",
        "cobertura-coverage.xml",
    ] {
        assert!(is_report(Path::new(name)), "{name}");
    }
    for name in ["pom.xml", "info.txt", "main.rs"] {
        assert!(!is_report(Path::new(name)), "{name}");
    }
}

#[test]
fn a_report_is_read_and_a_missing_one_says_what_to_install() {
    let dir = std::env::temp_dir().join(format!("atelier-coverage-load-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src/a.rs"), "fn main() {}\n").unwrap();
    let report = dir.join("lcov.info");
    std::fs::write(&report, "SF:src/a.rs\nDA:1,4\nDA:2,0\nend_of_record\n").unwrap();
    let spec = Spec {
        reports: vec![report.clone()],
        format: Format::Lcov,
        base: dir.clone(),
        hint: "install it".into(),
    };
    let loaded = load(&spec, "tests".into()).unwrap();
    assert_eq!(loaded.total().lines, 2);
    assert_eq!(loaded.total().covered, 1);
    let marks = model::marks(loaded.find(&dir.join("src/a.rs")).unwrap());
    assert_eq!(marks.len(), 2);
    std::fs::remove_file(&report).unwrap();
    let error = load(&spec, "tests".into()).err().unwrap();
    assert!(error.contains("install it"), "{error}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_delivered_report_is_taken_by_the_plugin() {
    deliver(
        Spec {
            reports: Vec::new(),
            format: Format::Lcov,
            base: PathBuf::new(),
            hint: String::new(),
        },
        "x".into(),
    );
    assert!(!INBOX.lock().unwrap().is_empty());
    INBOX.lock().unwrap().clear();
}
