use super::*;
use std::time::{Duration, Instant};

#[test]
fn big_diffs_are_cut_at_a_line() {
    assert_eq!(trim_diff("+a\n", 10), ("+a\n".to_string(), None));
    assert_eq!(
        trim_diff("line1\nline2\nline3\n", 9),
        ("line1\n".to_string(), Some(18))
    );
    // Never in the middle of a character.
    assert_eq!(trim_diff("ééé\n", 3), ("é".to_string(), Some(7)));
}

#[test]
fn conventional_commits_are_followed_when_the_history_does() {
    let subjects = |s: &[&str]| s.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    assert!(conventional(&subjects(&[
        "feat: a",
        "fix(ui): b",
        "Merge x"
    ])));
    assert!(conventional(&subjects(&[
        "feat!: break",
        "chore(deps)!: up"
    ])));
    assert!(!conventional(&subjects(&[
        "Add thing",
        "Fix bug",
        "feat: x"
    ])));
    assert!(!conventional(&subjects(&[
        "Feat: x",
        "feat:x",
        "fix(ui: y"
    ])));
    assert!(!conventional(&[]));
}

#[test]
fn the_request_has_the_history_and_the_diff() {
    let history = vec!["feat: a".to_string(), "fix(git): b".to_string()];
    let request = request("model", "+x\n", None, &history);
    assert_eq!(request.model, "model");
    let system = request.system.unwrap();
    assert!(
        system.contains("Conventional Commits: follow them"),
        "{system}"
    );
    let message = &request.messages[0].content;
    assert!(message.contains("- feat: a\n- fix(git): b"));
    assert!(message.ends_with("```diff\n+x\n```"), "{message}");

    let plain = vec!["Add the parser".to_string(), "Fix a crash".to_string()];
    let request = super::request("model", "+x", Some(90_000), &plain);
    assert!(
        request
            .system
            .unwrap()
            .contains("do not use Conventional Commits")
    );
    assert!(
        request.messages[0]
            .content
            .contains("only its first 2 of 90000 bytes")
    );
}

#[test]
fn the_message_loses_its_fence_and_quotes() {
    assert_eq!(clean_message("```text\nfeat: x\n```"), "feat: x");
    assert_eq!(clean_message("\"fix: y\""), "fix: y");
    assert_eq!(clean_message("  docs: z\n\nbody\n"), "docs: z\n\nbody");
}

fn wait(generation: &mut Generation) -> Step {
    let start = Instant::now();
    loop {
        match generation.poll() {
            Step::Waiting | Step::Text(_) if start.elapsed() < Duration::from_secs(5) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            step => return step,
        }
    }
}

/// Nothing is asked of the provider without a diff, or when git failed.
#[test]
fn no_diff_no_request() {
    let config = ProviderConfig {
        id: "p".into(),
        kind: ai::ProviderKind::Ollama,
        name: "P".into(),
        base_url: None,
        models: Vec::new(),
    };
    let mut empty = Generation::start(
        config.clone(),
        "m".into(),
        || Ok((" \n".into(), Vec::new())),
        || {},
    );
    assert!(matches!(wait(&mut empty), Step::Failed(_)));
    let mut failed = Generation::start(config, "m".into(), || Err("no git".into()), || {});
    assert_eq!(wait(&mut failed), Step::Failed("no git".into()));
}
