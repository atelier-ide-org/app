use super::*;
use std::fs;

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(String::from).collect()
}

fn plan(line: &str) -> Plan {
    parse(&words(line)).expect("plan")
}

#[test]
fn cargo_run_builds_the_program() {
    let plan = plan("cargo run");
    assert!(!plan.test);
    assert_eq!(plan.build, ["build", "--message-format=json"]);
    assert!(plan.args.is_empty());
}

#[test]
fn the_options_of_cargo_run_go_to_the_build_and_the_rest_to_the_program() {
    let plan = plan("cargo run --release --bin demo -p app -- --port 80 -- x");
    assert_eq!(
        plan.build,
        [
            "build",
            "--release",
            "--bin",
            "demo",
            "-p",
            "app",
            "--message-format=json"
        ]
    );
    assert_eq!(plan.args, ["--port", "80", "--", "x"]);
    let example = self::plan("cargo +nightly r --example hello first --second");
    assert_eq!(
        example.build,
        [
            "+nightly",
            "build",
            "--example",
            "hello",
            "--message-format=json"
        ]
    );
    assert_eq!(example.args, ["first", "--second"]);
}

#[test]
fn cargo_test_builds_the_tests_without_running_them() {
    let plan = plan(
        "cargo test --color never --lib adds --no-fail-fast --message-format short -- --exact --nocapture",
    );
    assert!(plan.test);
    assert_eq!(
        plan.build,
        [
            "test",
            "--color",
            "never",
            "--lib",
            "--no-run",
            "--message-format=json"
        ]
    );
    assert_eq!(plan.args, ["adds", "--exact", "--nocapture"]);
    let one = self::plan("cargo t --test api --no-run");
    assert_eq!(
        one.build,
        ["test", "--test", "api", "--no-run", "--message-format=json"]
    );
}

#[test]
fn another_cargo_command_is_refused() {
    let error = parse(&words("cargo fmt --all")).expect_err("not debugged");
    assert!(
        error.contains("cargo run") && error.contains("cargo fmt"),
        "{error}"
    );
    assert!(parse(&words("cargo")).is_err());
}

const MESSAGES: &str = r#"{"reason":"compiler-artifact","package_id":"path+file:///p/dep#0.1.0","manifest_path":"/p/dep/Cargo.toml","target":{"kind":["lib"],"crate_types":["lib"],"name":"dep","src_path":"/p/dep/src/lib.rs","edition":"2021","doc":true,"doctest":true,"test":true},"profile":{"opt_level":"0","debuginfo":2,"debug_assertions":true,"overflow_checks":true,"test":false},"features":[],"filenames":["/p/target/debug/libdep.rlib"],"executable":null,"fresh":true}
{"reason":"compiler-artifact","package_id":"path+file:///p#app@0.1.0","manifest_path":"/p/Cargo.toml","target":{"kind":["custom-build"],"name":"build-script-build"},"profile":{"test":false},"executable":"/p/target/debug/build/app-1/build-script-build","fresh":true}
{"reason":"compiler-message","package_id":"path+file:///p#app@0.1.0","manifest_path":"/p/Cargo.toml","target":{"kind":["bin"],"name":"app"},"message":{"rendered":"warning: unused variable: `x`\n","level":"warning","message":"unused variable: `x`","spans":[]}}
{"reason":"compiler-artifact","package_id":"path+file:///p#app@0.1.0","manifest_path":"/p/Cargo.toml","target":{"kind":["bin"],"crate_types":["bin"],"name":"app","src_path":"/p/src/main.rs"},"profile":{"opt_level":"0","debuginfo":2,"test":false},"features":[],"filenames":["/p/target/debug/app"],"executable":"/p/target/debug/app","fresh":false}
{"reason":"compiler-artifact","package_id":"path+file:///p#app@0.1.0","manifest_path":"/p/Cargo.toml","target":{"kind":["test"],"crate_types":["bin"],"name":"api","src_path":"/p/tests/api.rs"},"profile":{"opt_level":"0","debuginfo":2,"test":true},"features":[],"filenames":["/p/target/debug/deps/api-0123"],"executable":"/p/target/debug/deps/api-0123","fresh":false}
not json
{"reason":"build-finished","success":true}"#;

fn built(messages: &str) -> (Built, Vec<String>) {
    let mut built = Built::default();
    let names = messages.lines().filter_map(|l| built.read(l)).collect();
    (built, names)
}

#[test]
fn the_executables_are_read_from_the_messages_of_cargo() {
    let (built, names) = built(MESSAGES);
    assert_eq!(names, ["dep", "build-script-build", "app", "api"]);
    assert!(built.errors.is_empty());
    let program = built.candidates(&plan("cargo run"));
    assert_eq!(program.len(), 1);
    assert_eq!(program[0].name, "app");
    assert_eq!(program[0].executable, Path::new("/p/target/debug/app"));
    assert_eq!(program[0].package, Path::new("/p"));
    assert!(!program[0].test);
    let tests = built.candidates(&plan("cargo test"));
    assert_eq!(tests.len(), 1);
    assert_eq!(
        tests[0].executable,
        Path::new("/p/target/debug/deps/api-0123")
    );
}

#[test]
fn the_errors_of_the_compiler_are_kept() {
    let (built, _) = built(
        r#"{"reason":"compiler-message","manifest_path":"/p/Cargo.toml","target":{"name":"app"},"message":{"rendered":"error[E0425]: cannot find value `y`\n --> src/main.rs:2:5\n\n","level":"error","message":"cannot find value `y`"}}
{"reason":"compiler-message","manifest_path":"/p/Cargo.toml","target":{"name":"app"},"message":{"rendered":null,"level":"error","message":"aborting due to 1 previous error"}}
{"reason":"build-finished","success":false}"#,
    );
    assert_eq!(
        built.errors,
        [
            "error[E0425]: cannot find value `y`\n --> src/main.rs:2:5",
            "aborting due to 1 previous error"
        ]
    );
    assert!(built.artifacts.is_empty());
}

#[test]
fn the_tests_asked_to_a_test_binary() {
    let args = words("adds --skip slow --test-threads 1 --exact --nocapture parses");
    assert_eq!(test_filters(&args), (vec!["adds", "parses"], true));
    assert_eq!(test_filters(&words("--nocapture")), (vec![], false));
}

#[test]
fn a_test_binary_has_a_test_or_not() {
    let listing = "math::adds: test\nmath::adds_twice: test\nspeed: benchmark\n";
    assert!(lists_test(listing, &[], false));
    assert!(lists_test(listing, &["adds"], false));
    assert!(!lists_test(listing, &["adds"], true));
    assert!(lists_test(listing, &["nothing", "math::adds_twice"], true));
    assert!(!lists_test(listing, &["speed"], false));
    assert!(!lists_test("", &[], false));
}

#[test]
fn the_launch_request_of_codelldb() {
    let args = words("--port 80");
    let request = launch(
        "demo",
        Path::new("/p/target/debug/app"),
        &args,
        Path::new("/p"),
        json!({"RUST_LOG": "debug"}),
    );
    assert_eq!(
        request,
        json!({
            "type": "lldb",
            "request": "launch",
            "name": "demo",
            "program": "/p/target/debug/app",
            "args": ["--port", "80"],
            "cwd": "/p",
            "env": {"RUST_LOG": "debug"},
            "terminal": "console",
            "sourceLanguages": ["rust"],
        })
    );
}

#[test]
fn the_active_file_is_the_root_of_a_program_an_example_or_a_test() {
    let root = std::env::temp_dir().join(format!("atelier-debug-rust-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for (file, text) in [
        (
            "Cargo.toml",
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n",
        ),
        ("src/main.rs", "mod util;\nfn main() {}\n"),
        ("src/util.rs", ""),
        ("src/bin/tool.rs", "fn main() {}\n"),
        ("examples/hello.rs", "fn main() {}\n"),
        ("tests/api.rs", "#[test]\nfn works() {}\n"),
    ] {
        let path = root.join(file);
        fs::create_dir_all(path.parent().expect("folder")).expect("folder");
        fs::write(path, text).expect("file");
    }
    let build = |file: &str| {
        plan_of_file(&root.join(file), &root).map(|(dir, plan)| {
            assert_eq!(dir, root);
            plan.build.join(" ")
        })
    };
    assert_eq!(
        build("src/main.rs").as_deref(),
        Ok("build --bin app --message-format=json")
    );
    assert_eq!(
        build("src/bin/tool.rs").as_deref(),
        Ok("build --bin tool --message-format=json")
    );
    assert_eq!(
        build("examples/hello.rs").as_deref(),
        Ok("build --example hello --message-format=json")
    );
    assert_eq!(
        build("tests/api.rs").as_deref(),
        Ok("test --test api --no-run --message-format=json")
    );
    let error = build("src/util.rs").expect_err("a module");
    assert!(error.contains("util.rs"), "{error}");
    let _ = fs::remove_dir_all(&root);
}
