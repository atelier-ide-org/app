use super::*;

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(String::from).collect()
}

fn plan(line: &str) -> Plan {
    parse(&words(line)).expect("plan")
}

#[test]
fn reads_go_run() {
    let found = plan("go run -tags dev . -port 80");
    assert!(!found.test);
    assert_eq!(found.program, ".");
    assert_eq!(found.build_flags, words("-tags dev"));
    assert_eq!(found.args, words("-port 80"));

    let files = plan("go run main.go util.go input.txt");
    assert_eq!(files.program, ".");
    assert_eq!(files.args, words("input.txt"));

    assert_eq!(plan("go run ./cmd/server").program, "./cmd/server");
    assert!(parse(&words("go build .")).is_err());
}

#[test]
fn reads_go_test() {
    let found = plan("go test -v -run TestAdd -race ./store -args extra");
    assert!(found.test);
    assert_eq!(found.program, "./store");
    assert_eq!(found.args, words("-test.v -test.run TestAdd extra"));
    assert_eq!(found.build_flags, words("-race"));
    assert_eq!(plan("go test").program, ".");
    assert_eq!(
        plan("go test -run=^TestA$").args,
        words("-test.run ^TestA$")
    );
    assert!(parse(&words("go test ./...")).is_err());
}

#[test]
fn asks_delve_to_build_the_package() {
    let cwd = std::env::temp_dir();
    let arguments = launch("app", &plan("go test ./store"), &cwd, serde_json::json!({}));
    assert_eq!(arguments["mode"], "test");
    assert_eq!(
        arguments["program"],
        text(&crate::features::testing::modules::normalize(
            &cwd.join("./store")
        ))
    );
    let arguments = launch(
        "app",
        &plan("go run example.com/app/cmd"),
        &cwd,
        serde_json::json!({}),
    );
    assert_eq!(arguments["mode"], "debug");
    assert_eq!(arguments["program"], "example.com/app/cmd");
}
