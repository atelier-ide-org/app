use super::*;
use crate::features::testing::{
    command::Pick,
    targets::{self, Kind},
};

/// Every event of a run, to its end.
fn events(request: Request) -> Vec<Event> {
    let run = Run::start(request, || {});
    let mut out = Vec::new();
    let start = Instant::now();
    loop {
        match run.next() {
            Ok(event) => out.push(event),
            Err(TryRecvError::Disconnected) => return out,
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(10)),
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "no end: {out:?}"
        );
    }
}

fn cargo_project(name: &str, test: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("atelier-run-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).expect("folder");
    let manifest =
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";
    std::fs::write(root.join("Cargo.toml"), manifest).expect("manifest");
    std::fs::write(root.join("src/lib.rs"), test).expect("source");
    root
}

#[test]
fn cargo_runs_one_test_and_says_why_it_failed() {
    let root = cargo_project(
        "one",
        "#[cfg(test)]\nmod tests {\n    #[test]\n    fn good() {}\n    #[test]\n    fn bad() { assert_eq!(1, 2); }\n}\n",
    );
    let all = events(Request {
        root: root.clone(),
        near: None,
        picks: vec![Pick {
            file: root.join("src/lib.rs"),
            path: vec!["tests".into(), "bad".into()],
            suite: false,
            many: false,
            id: None,
        }],
        title: "bad".into(),
        coverage: false,
    });
    let mut cases: Vec<&Case> = Vec::new();
    for event in &all {
        if let Event::Cases(some) = event {
            cases.extend(some);
        }
    }
    assert!(!cases.is_empty(), "{all:?}");
    assert!(cases.iter().all(|c| c.id == "tests::bad"), "{cases:?}");
    assert!(
        cases.iter().any(|c| c.message.contains("assertion")),
        "{cases:?}"
    );
    assert_eq!(cases[0].file, Some(root.join("src/lib.rs")));
    assert!(
        matches!(all.last(), Some(Event::Ended(Some(101)))),
        "{all:?}"
    );
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_stopped_run_ends_with_its_tests() {
    let root = cargo_project(
        "stop",
        "#[test]\nfn sleeps() { std::thread::sleep(std::time::Duration::from_secs(90)); }\n",
    );
    let run = Run::start(
        Request {
            root: root.clone(),
            near: None,
            picks: Vec::new(),
            title: "stop".into(),
            coverage: false,
        },
        || {},
    );
    let start = Instant::now();
    let mut stopped = None;
    loop {
        match run.next() {
            // The test program is there: stopping cargo alone would leave it.
            Ok(Event::Total(_)) => {
                run.stop();
                stopped = Some(Instant::now());
            }
            Ok(Event::Ended(code)) => {
                assert_eq!(code, None);
                break;
            }
            Ok(_) => {}
            Err(TryRecvError::Disconnected) => panic!("no end"),
            Err(TryRecvError::Empty) => std::thread::sleep(Duration::from_millis(10)),
        }
        assert!(start.elapsed() < Duration::from_secs(80), "still running");
    }
    let stopped = stopped.expect("it ran");
    assert!(stopped.elapsed() < Duration::from_secs(10));
    let _ = std::fs::remove_dir_all(&root);
}

/// Runs the tests of the file `ATELIER_TESTS` with the runner it has, and prints the results;
/// `ATELIER_TEST_NAME="math (x)/adds"` for one of them, `ATELIER_TESTS_ROOT` for the project.
#[test]
#[ignore]
fn real_runner() {
    let Some(file) = std::env::var_os("ATELIER_TESTS").map(PathBuf::from) else {
        return;
    };
    let root = std::env::var_os("ATELIER_TESTS_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| file.parent().expect("folder").to_path_buf());
    let path: Vec<String> = std::env::var("ATELIER_TEST_NAME")
        .map(|n| n.split('/').map(str::to_string).collect())
        .unwrap_or_default();
    let text = std::fs::read_to_string(&file).expect("file");
    let targets = targets::find(&file, crate::project::language(&file), &text);
    let target = targets.iter().find(|t| t.path == path);
    assert!(path.is_empty() || target.is_some(), "{targets:?}");
    let all = events(Request {
        root,
        near: None,
        picks: vec![Pick {
            file,
            path,
            suite: target.is_none_or(|t| t.kind == Kind::Suite),
            many: target.is_some_and(|t| t.many),
            id: None,
        }],
        title: String::new(),
        coverage: false,
    });
    for event in all {
        match event {
            Event::Line(line) => println!("| {line}"),
            Event::Cases(cases) => {
                for c in cases {
                    let why = c.message.lines().next().unwrap_or("");
                    println!("=> {:?} {} [{}] {why}", c.status, c.shown.join(" > "), c.id);
                }
            }
            other => println!("=> {other:?}"),
        }
    }
}
