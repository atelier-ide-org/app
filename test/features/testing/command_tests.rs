use super::*;
use std::fs;

/// A project in the temporary folder, removed at the end.
struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let root =
            std::env::temp_dir().join(format!("atelier-testing-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        for (file, text) in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("folder")).expect("folder");
            fs::write(path, text).expect("file");
        }
        Self(root)
    }

    fn plan(&self, picks: Vec<Pick>) -> Result<Plan, String> {
        plan(&Request {
            root: self.0.clone(),
            near: None,
            picks,
            title: String::new(),
            coverage: false,
        })
    }

    fn pick(&self, file: &str, path: &[&str], suite: bool, many: bool) -> Pick {
        Pick {
            file: self.0.join(file),
            path: path.iter().map(|p| p.to_string()).collect(),
            suite,
            many,
            id: None,
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const CARGO: &str = "[package]\nname = \"my-app\"\nversion = \"0.1.0\"\n";

#[test]
fn cargo_gets_the_full_name_of_a_test() {
    let project = Project::new(
        "cargo",
        &[
            ("Cargo.toml", CARGO),
            ("src/lib.rs", "mod a;"),
            ("src/a.rs", "#[test]\nfn t() {}"),
            ("src/lost.rs", ""),
            ("tests/it.rs", ""),
        ],
    );
    let args = |pick| {
        let plan = project.plan(vec![pick]).expect("plan");
        plan.args[3..].join(" ")
    };
    assert_eq!(
        args(project.pick("src/a.rs", &["t"], false, false)),
        "--lib -- a::t --exact --include-ignored"
    );
    assert_eq!(
        args(project.pick("src/a.rs", &["tests"], true, false)),
        "--lib -- a::tests::"
    );
    assert_eq!(
        args(project.pick("src/a.rs", &[], true, false)),
        "--lib -- a::"
    );
    assert_eq!(
        args(project.pick("tests/it.rs", &[], true, false)),
        "--test it"
    );
    // A file no `mod` names is not compiled: its tests cannot run.
    let lost = project.pick("src/lost.rs", &["t"], false, false);
    assert!(project.plan(vec![lost]).is_err());
    let all = project.plan(Vec::new()).expect("plan");
    assert_eq!(all.args[3..].join(" "), "--workspace --no-fail-fast");
}

#[test]
fn the_failures_of_a_workspace_name_their_packages() {
    let package = |name: &str| CARGO.replace("my-app", name);
    let project = Project::new(
        "workspace",
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"a\", \"b\"]\n"),
            ("a/Cargo.toml", &package("a")),
            ("a/src/lib.rs", ""),
            ("b/Cargo.toml", &package("b")),
            ("b/src/lib.rs", ""),
        ],
    );
    let picks = ["a/src/lib.rs", "b/src/lib.rs"]
        .iter()
        .map(|f| Pick {
            id: Some("t".into()),
            ..project.pick(f, &["t"], false, false)
        })
        .collect();
    let plan = project.plan(picks).expect("plan");
    assert_eq!(
        plan.args[3..].join(" "),
        "-p a -p b --no-fail-fast -- t t --exact --include-ignored"
    );
}

#[test]
fn the_runner_of_a_file_is_the_one_it_imports_or_depends_on() {
    let project = Project::new(
        "js",
        &[
            (
                "package.json",
                r#"{"devDependencies": {"vitest": "5"}, "scripts": {}}"#,
            ),
            ("a.test.ts", ""),
            ("node.test.js", "import { test } from 'node:test';"),
            ("bun.test.ts", "import { test } from \"bun:test\";"),
            ("pkg/package.json", r#"{"devDependencies": {"jest": "30"}}"#),
            ("pkg/b.test.js", ""),
        ],
    );
    let runner = |file: &str| js_runner(&project.0.join(file), &project.0).expect("a runner");
    assert_eq!(runner("a.test.ts"), (Js::Vitest, project.0.clone()));
    assert_eq!(runner("node.test.js").0, Js::Node);
    assert_eq!(runner("bun.test.ts").0, Js::Bun);
    assert_eq!(runner("pkg/b.test.js"), (Js::Jest, project.0.join("pkg")));
    // Vitest is in package.json, not in node_modules.
    let pick = project.pick("a.test.ts", &["x"], false, false);
    assert!(project.plan(vec![pick]).is_err());
    let pick = project.pick("bun.test.ts", &["math (x)", "each %s"], false, true);
    let plan = project.plan(vec![pick]).expect("plan");
    assert_eq!(plan.program, "bun");
    assert_eq!(plan.args[1], "./bun.test.ts");
    assert_eq!(
        plan.args.last().map(String::as_str),
        Some(r"^math \(x\) each .*$")
    );
}

#[test]
fn pytest_gets_the_node_of_a_test() {
    let project = Project::new(
        "py",
        &[("api/pyproject.toml", ""), ("api/tests/test_a.py", "")],
    );
    let path = ["TestMath", "test_add"];
    let pick = project.pick("api/tests/test_a.py", &path, false, false);
    let plan = project.plan(vec![pick]).expect("plan");
    assert_eq!(plan.places.dir, project.0.join("api"));
    assert_eq!(
        plan.args.last().map(String::as_str),
        Some("tests/test_a.py::TestMath::test_add")
    );
}

#[test]
fn maven_and_gradle_get_the_class() {
    let source = "package com.acme;\nclass AppTest {}\n";
    let project = Project::new(
        "java",
        &[
            ("m/pom.xml", "<project/>"),
            ("m/src/test/java/com/acme/AppTest.java", source),
            ("g/settings.gradle", ""),
            ("g/lib/build.gradle", ""),
            ("g/lib/src/test/java/com/acme/AppTest.java", source),
        ],
    );
    let file = "src/test/java/com/acme/AppTest.java";
    let path = ["AppTest", "Inner", "adds"];
    let pick = project.pick(&format!("m/{file}"), &path, false, false);
    let plan = project.plan(vec![pick]).expect("plan");
    let wanted = "-Dtest=com.acme.AppTest$Inner#adds".to_string();
    assert!(plan.args.contains(&wanted), "{:?}", plan.args);
    assert!(matches!(&plan.report, Report::Folders(f)
        if f[..] == [project.0.join("m/target/surefire-reports")]));
    let pick = project.pick(&format!("g/lib/{file}"), &["AppTest"], true, false);
    let plan = project.plan(vec![pick]).expect("plan");
    assert_eq!(plan.places.dir, project.0.join("g"));
    assert_eq!(
        plan.args[1..].join(" "),
        ":lib:cleanTest :lib:test --tests com.acme.AppTest"
    );
    let report = project.0.join("g/lib/build/test-results/test/TEST-x.xml");
    assert_eq!(
        java_source("com.acme.AppTest$Inner", &report),
        Some(project.0.join("g/lib").join(file))
    );
}

const GO_TESTS: &str = "\
package store

import \"testing\"

func TestAdd(t *testing.T) {}

func TestRemove(t *testing.T) {}

func BenchmarkAdd(b *testing.B) {}
";

#[test]
fn go_runs_the_tests_asked_for_in_their_package() {
    let project = Project::new(
        "go",
        &[
            ("go.mod", "module example.com/app\n"),
            ("store/store_test.go", GO_TESTS),
        ],
    );
    let plan = project
        .plan(vec![project.pick(
            "store/store_test.go",
            &["TestAdd"],
            false,
            false,
        )])
        .expect("plan");
    assert_eq!(plan.program, "go");
    assert_eq!(
        plan.args,
        words(&["test", "-json", "-run", "^TestAdd$", "./store"])
    );
    assert_eq!(plan.places.dir, project.0);
    assert!(matches!(&plan.live, Live::GoTest { path, .. } if path == "example.com/app"));

    // A whole file: its tests, and its benchmarks alone with -bench.
    let plan = project
        .plan(vec![project.pick("store/store_test.go", &[], false, false)])
        .expect("plan");
    assert_eq!(
        plan.args,
        words(&[
            "test",
            "-json",
            "-bench",
            "^BenchmarkAdd$",
            "-run",
            "^(TestAdd|TestRemove)$",
            "./store"
        ])
    );

    // The whole project.
    let plan = project.plan(Vec::new()).expect("plan");
    assert_eq!(plan.args, words(&["test", "-json", "./..."]));
}

#[test]
fn go_pattern_of_a_subtest() {
    let pick = Pick {
        file: PathBuf::from("a_test.go"),
        path: vec!["TestTable".into(), "one case".into()],
        suite: false,
        many: false,
        id: None,
    };
    assert_eq!(
        go_pattern(&[&pick]).as_deref(),
        Some("^TestTable$/^one_case$")
    );
    assert_eq!(go_pattern(&[]), None);
}

#[test]
fn kotlin_tests_run_through_gradle() {
    let source = "package com.acme\n\nclass CalcTest {\n    @Test\n    fun adds() {}\n}\n";
    let file = "app/src/test/kotlin/com/acme/CalcTest.kt";
    let project = Project::new(
        "kotlin",
        &[
            ("settings.gradle.kts", ""),
            ("app/build.gradle.kts", ""),
            (file, source),
        ],
    );
    let pick = project.pick(file, &["CalcTest", "adds"], false, false);
    let plan = project.plan(vec![pick]).expect("plan");
    assert_eq!(
        plan.args[1..].join(" "),
        ":app:cleanTest :app:test --tests com.acme.CalcTest.adds"
    );
    let report = project.0.join("app/build/test-results/test/TEST-x.xml");
    assert_eq!(
        java_source("com.acme.CalcTest", &report),
        Some(project.0.join(file))
    );
}

#[test]
fn dotnet_takes_the_tests_by_their_full_name() {
    let source = "namespace Acme.Tests;\n\npublic class CalcTests\n{\n    [Fact]\n    public void Adds() {}\n}\n";
    let project = Project::new(
        "dotnet",
        &[
            ("App.sln", ""),
            ("tests/Tests.csproj", "<Project/>"),
            ("tests/CalcTests.cs", source),
        ],
    );
    let pick = project.pick("tests/CalcTests.cs", &["CalcTests", "Adds"], false, false);
    let plan = project.plan(vec![pick]).expect("plan");
    assert_eq!(plan.program, "dotnet");
    assert_eq!(plan.args[..2], ["test", "tests/Tests.csproj"]);
    assert!(
        plan.args[2..4]
            .join(" ")
            .starts_with("--logger trx;LogFileName=atelier-tests-")
    );
    assert_eq!(
        plan.args[6..],
        ["--filter", "FullyQualifiedName=Acme.Tests.CalcTests.Adds"]
    );
    assert!(matches!(&plan.report, Report::Trx(_)));
    // A group, and a theory whose cases carry their arguments.
    let class = project.pick("tests/CalcTests.cs", &["CalcTests"], true, false);
    assert_eq!(
        dotnet_filter(&class, "Acme.Tests"),
        "FullyQualifiedName~Acme.Tests.CalcTests"
    );
    let theory = project.pick(
        "tests/CalcTests.cs",
        &["Outer", "Inner", "Many"],
        false,
        true,
    );
    assert_eq!(
        dotnet_filter(&theory, ""),
        "FullyQualifiedName~Outer+Inner.Many"
    );
    // The whole project: the solution of the root.
    let plan = project.plan(Vec::new()).expect("plan");
    assert_eq!(plan.args[1], "App.sln");
    assert_eq!(
        csharp_source("Acme.Tests.CalcTests", &project.0),
        Some(project.0.join("tests/CalcTests.cs"))
    );
    assert_eq!(csharp_source("Other.CalcTests", &project.0), None);
}

#[test]
fn ctest_runs_the_tests_of_a_cmake_project_once_built() {
    let test = "#include <gtest/gtest.h>\nTEST(Math, Adds) {}\nTEST(Text, Trims) {}\n";
    let project = Project::new(
        "ctest",
        &[
            (
                "CMakeLists.txt",
                "project(x)\nenable_testing()\nadd_subdirectory(tests)\n",
            ),
            ("tests/CMakeLists.txt", "add_executable(t math_test.cpp)\n"),
            ("tests/math_test.cpp", test),
        ],
    );
    let pick = project.pick("tests/math_test.cpp", &["Math", "Adds"], false, false);
    let plan = project.plan(vec![pick]).expect("plan");
    assert_eq!(plan.program, "ctest");
    assert_eq!(plan.places.dir, project.0);
    assert_eq!(
        plan.args[..6],
        [
            "--test-dir",
            "build",
            "-C",
            "Debug",
            "--output-on-failure",
            "--output-junit"
        ]
    );
    assert_eq!(plan.args[7..], ["-R", "^Math\\.Adds$"]);
    assert!(matches!(plan.report, Report::Junit(_, Flavor::Ctest)));
    // Configured, then built.
    assert_eq!(plan.before.len(), 2);
    assert_eq!(plan.before[1].1, ["--build", "build", "--config", "Debug"]);
    let file = project.pick("tests/math_test.cpp", &[], true, false);
    let plan = project.plan(vec![file]).expect("plan");
    assert_eq!(plan.args[7..], ["-R", "^Math\\.|^Text\\."]);
}

#[test]
fn the_filters_of_ctest_and_googletest() {
    let pick = |path: &[&str], many: bool, id: Option<&str>| Pick {
        file: PathBuf::from("/p/t.cpp"),
        path: path.iter().map(|p| p.to_string()).collect(),
        suite: path.len() < 2,
        many,
        id: id.map(str::to_string),
    };
    let suites = |_: &Path| vec!["A".to_string(), "B".to_string()];
    let none = |_: &Path| Vec::new();
    let test = pick(&["A", "b"], false, None);
    let suite = pick(&["A"], false, None);
    let file = pick(&[], false, None);
    let param = pick(&["P", "each"], true, None);
    let known = pick(&["A", "b"], false, Some("A.b"));
    assert_eq!(ctest_filter(&[&test], &suites).as_deref(), Some("^A\\.b$"));
    assert_eq!(ctest_filter(&[&suite], &suites).as_deref(), Some("^A\\."));
    assert_eq!(
        ctest_filter(&[&file], &suites).as_deref(),
        Some("^A\\.|^B\\.")
    );
    assert_eq!(ctest_filter(&[&file], &none), None);
    assert_eq!(
        ctest_filter(&[&param], &none).as_deref(),
        Some("P\\.each(/|$)")
    );
    assert_eq!(
        ctest_filter(&[&known, &suite], &none).as_deref(),
        Some("^A\\.b$|^A\\.")
    );
    assert_eq!(ctest_filter(&[], &none), None);
    assert_eq!(gtest_filter(&[&test], &suites).as_deref(), Some("A.b"));
    assert_eq!(
        gtest_filter(&[&suite, &param], &suites).as_deref(),
        Some("A.*:*P.each*")
    );
    assert_eq!(gtest_filter(&[&file], &suites).as_deref(), Some("A.*:B.*"));
    assert_eq!(gtest_filter(&[&file], &none), None);
    assert_eq!(
        gtest_suites("TEST(A, x) {}\nTEST_F(B, y) {}\nTEST(A, z) {}\n"),
        ["A", "B"]
    );
}

#[test]
fn a_c_file_outside_of_cmake_has_no_runner() {
    let project = Project::new("nocmake", &[("main.c", "int main() {}\n")]);
    let pick = project.pick("main.c", &[], true, false);
    assert!(project.plan(vec![pick]).is_err());
}
