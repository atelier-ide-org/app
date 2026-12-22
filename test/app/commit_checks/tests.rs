use super::*;

fn json_target(text: &str) -> (Service, Target) {
    let service = Service::default();
    service.add(Box::new(crate::languages::json::Json::new(
        Default::default(),
    )));
    let path = PathBuf::from("/p/a.json");
    let target = Target {
        doc: DocRef {
            key: 9,
            path: Some(path.clone()),
            language: "json".into(),
        },
        path,
        text: text.into(),
        version: 1,
        open: false,
    };
    service.update(&target.doc, &target.text, 1);
    (service, target)
}

#[test]
fn the_checks_asked_change_the_text() {
    let (service, target) = json_target("{\"a\":1}");
    let reformat = CommitChecks {
        reformat: true,
        ..Default::default()
    };
    assert_eq!(check_file(&service, &target, reformat), "{\n  \"a\": 1\n}");
    // Nothing asked, or nothing to do for the language: the text stays.
    assert_eq!(
        check_file(&service, &target, CommitChecks::default()),
        target.text
    );
    let others = CommitChecks {
        optimize_imports: true,
        cleanup: true,
        ..Default::default()
    };
    assert_eq!(check_file(&service, &target, others), target.text);
    assert!(fixes_of(&service, &target).is_empty());
}

#[test]
fn fixes_are_for_one_text() {
    assert_eq!(stamp("a"), stamp("a"));
    assert_ne!(stamp("a"), stamp("b"));
    assert!(!CommitChecks::default().any());
    assert!(
        CommitChecks {
            cleanup: true,
            ..Default::default()
        }
        .any()
    );
}
