use super::*;

fn places() -> Places {
    let root = std::env::temp_dir().join("atelier-reports");
    Places {
        dir: root.clone(),
        root,
    }
}

/// The name in the tree, the status and the first line of the message.
fn brief(cases: &[Case]) -> Vec<(String, Status, String)> {
    cases
        .iter()
        .map(|c| {
            let message = c.message.lines().next().unwrap_or("").to_string();
            (c.shown.join(" > "), c.status, message)
        })
        .collect()
}

fn one(shown: &str, status: Status, message: &str) -> (String, Status, String) {
    (shown.to_string(), status, message.to_string())
}

fn cargo(several: bool) -> Cargo {
    let module = |path: &str, file: &str| Module {
        target: vec!["--lib".into()],
        crate_name: "app".into(),
        root: "src/lib.rs".into(),
        path: path
            .split("::")
            .filter(|p| !p.is_empty())
            .map(str::to_string)
            .collect(),
        file: file.into(),
    };
    Cargo::new(
        Arc::new(vec![
            module("", "src/lib.rs"),
            module("editor", "src/editor.rs"),
            module("editor::tests", "test/editor.rs"),
        ]),
        several,
    )
}

const CARGO: &str = r"   Compiling app v0.1.0
    Finished `test` profile in 0.5s
     Running unittests src\lib.rs (target\debug\deps\app-60a8fbd5f5f1c6a0.exe)

running 4 tests
test editor::tests::moves ... ok
test editor::tests::keeps - should panic ... ok
test editor::tests::slow ... ignored, needs a network
test editor::tests::breaks ... FAILED

failures:

---- editor::tests::breaks stdout ----

thread 'editor::tests::breaks' panicked at test\editor.rs:3:5:
left != right


failures:
    editor::tests::breaks

test result: FAILED. 2 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out
";

#[test]
fn cargo_tells_its_tests_as_they_end() {
    let mut reader = cargo(false);
    let mut total = 0;
    let mut cases = Vec::new();
    for line in CARGO.lines() {
        match reader.line(line) {
            Some(Told::Total(count)) => total += count,
            Some(Told::Case(case)) => cases.push(case),
            None => {}
        }
    }
    assert_eq!(total, 4);
    let of = |name: &str| format!("editor::tests > {name}");
    assert_eq!(
        brief(&cases),
        vec![
            one(&of("moves"), Status::Passed, ""),
            one(&of("keeps"), Status::Passed, ""),
            one(&of("slow"), Status::Skipped, "needs a network"),
            one(&of("breaks"), Status::Failed, ""),
            one(
                &of("breaks"),
                Status::Failed,
                r"thread 'editor::tests::breaks' panicked at test\editor.rs:3:5:"
            ),
        ]
    );
    // In the file of the longest module, by its name there.
    assert_eq!(cases[0].file.as_deref(), Some(Path::new("test/editor.rs")));
    assert_eq!(cases[0].path, ["moves"]);
    assert_eq!(cases[0].id, "editor::tests::moves");
}

#[test]
fn cargo_names_the_target_when_several_run() {
    let mut reader = cargo(true);
    reader.line(r"     Running unittests src/lib.rs (target/debug/deps/app-60a8fbd5f5f1c6a0)");
    let Some(Told::Case(case)) = reader.line("test editor::tests::moves ... ok") else {
        panic!("a case");
    };
    assert_eq!(case.shown, ["app", "editor::tests", "moves"]);
    reader.line("   Doc-tests app");
    let Some(Told::Case(case)) = reader.line("test src/lib.rs - f (line 3) ... ok") else {
        panic!("a case");
    };
    assert_eq!(case.shown, ["app (doc)", "src/lib.rs - f (line 3)"]);
    assert_eq!(case.file, None);
}

#[test]
fn jest_and_vitest_share_their_report() {
    let file = places().root.join("a.test.ts");
    let broken = places().root.join("b.test.ts");
    let test = |title: &str, status: &str, messages: &[&str]| {
        serde_json::json!({
            "ancestorTitles": ["", "math (x)"], "title": title, "status": status,
            "duration": 3, "failureMessages": messages, "location": {"line": 4, "column": 3}
        })
    };
    let report = serde_json::json!({"testResults": [
        {"name": file, "status": "failed", "assertionResults": [
            test("adds", "passed", &[]),
            test("breaks", "failed", &["\u{1b}[31mError: no\u{1b}[39m\n    at a.test.ts:4:38"]),
            test("skipped", "pending", &[]),
            test("twice", "passed", &[]),
            test("twice", "passed", &[]),
        ]},
        {"name": broken, "status": "failed", "message": "SyntaxError", "assertionResults": []},
    ]});
    let cases = jest(&report.to_string(), &places()).expect("report");
    assert_eq!(
        brief(&cases),
        vec![
            one("a.test.ts > math (x) > adds", Status::Passed, ""),
            one("a.test.ts > math (x) > breaks", Status::Failed, "Error: no"),
            one("a.test.ts > math (x) > skipped", Status::Skipped, ""),
            one("a.test.ts > math (x) > twice", Status::Passed, ""),
            one("a.test.ts > math (x) > twice (2)", Status::Passed, ""),
            one("b.test.ts", Status::Failed, "SyntaxError"),
        ]
    );
    assert_eq!(cases[0].path, ["math (x)", "adds"]);
    assert_eq!(cases[0].line, Some(3));
    assert_eq!(cases[0].seconds, Some(0.003));
    assert!(jest("no json", &places()).is_err());
}

#[test]
fn pytest_writes_the_class_with_the_module() {
    let report = r#"<?xml version="1.0" encoding="utf-8"?><testsuites name="pytest tests"><testsuite name="pytest"><testcase classname="tests.test_a.TestMath" name="test_small[1]" file="tests/test_a.py" line="4" time="0.001" /><testcase classname="tests.test_a.TestMath" name="test_small[5]" file="tests/test_a.py" line="4" time="0.001"><failure message="assert 5 &lt; 3">&gt;       assert n &lt; 3
E       assert 5 &lt; 3</failure></testcase><testcase classname="tests.test_a" name="test_skipped" file="tests/test_a.py" line="7" time="0.000"><skipped type="pytest.skip" message="later">test_a.py:8: later</skipped></testcase></testsuite></testsuites>"#;
    let cases = junit(report, Flavor::Pytest, &places(), None).expect("report");
    let of = |name: &str| format!("tests/test_a.py > {name}");
    assert_eq!(
        brief(&cases),
        vec![
            one(&of("TestMath > test_small[1]"), Status::Passed, ""),
            one(
                &of("TestMath > test_small[5]"),
                Status::Failed,
                ">       assert n < 3"
            ),
            one(&of("test_skipped"), Status::Skipped, "later"),
        ]
    );
    assert_eq!(cases[1].id, "tests/test_a.py::TestMath::test_small[5]");
    // The lines it prints as it goes give the same tests.
    let line = "tests/test_a.py::TestMath::test_small[5] FAILED             [ 50%]";
    let live = pytest_line(line, &places()).expect("a test");
    assert_eq!(live.shown, cases[1].shown);
    assert_eq!(live.path, cases[1].path);
    assert_eq!(live.status, Status::Failed);
    let summary = "FAILED tests/test_a.py::TestMath::test_small[5] - assert 5 < 3";
    assert_eq!(pytest_line(summary, &places()), None);
}

#[test]
fn node_and_bun_nest_their_groups() {
    let node = r#"<testsuites>
	<testsuite name="math (x)" tests="3">
		<testcase name="adds" time="0.0005" classname="math (x)" file="a.test.js"/>
		<testcase name="breaks" time="0.001" classname="math (x)" file="a.test.js" failure="2 == 3">
			<failure type="testCodeFailure" message="2 == 3">
Error [ERR_TEST_FAILURE]: 2 == 3
    at TestContext.&lt;anonymous> (file:///C:/a.test.js:5:31)
			</failure>
		</testcase>
		<testcase name="skipped" time="0.0003" classname="math (x)" file="a.test.js">
			<skipped type="skipped" message="true"/>
		</testcase>
	</testsuite>
	<testcase name="alone" time="0.0003" classname="test" file="a.test.js"/>
	<!-- tests 4 -->
</testsuites>"#;
    let cases = junit(node, Flavor::Nested, &places(), None).expect("report");
    assert_eq!(
        brief(&cases),
        vec![
            one("a.test.js > math (x) > adds", Status::Passed, ""),
            one(
                "a.test.js > math (x) > breaks",
                Status::Failed,
                "Error [ERR_TEST_FAILURE]: 2 == 3"
            ),
            one("a.test.js > math (x) > skipped", Status::Skipped, ""),
            one("a.test.js > alone", Status::Passed, ""),
        ]
    );
    assert!(cases[1].message.contains("TestContext.<anonymous>"));
    let bun = r#"<testsuites name="bun test">
  <testsuite name="a.test.ts" file="a.test.ts" tests="3">
    <testsuite name="math (x)" file="a.test.ts" line="2">
      <testcase name="each %s" time="0.1" file="a.test.ts" line="6" />
      <testcase name="each %s" time="0.1" file="a.test.ts" line="6" />
    </testsuite>
    <testcase name="alone" time="0.00002" file="a.test.ts" line="8" />
  </testsuite>
</testsuites>"#;
    let cases = junit(bun, Flavor::Nested, &places(), None).expect("report");
    assert_eq!(
        brief(&cases),
        vec![
            one("a.test.ts > math (x) > each %s", Status::Passed, ""),
            one("a.test.ts > math (x) > each %s (2)", Status::Passed, ""),
            one("a.test.ts > alone", Status::Passed, ""),
        ]
    );
    assert_eq!(cases[2].line, Some(7));
}

#[test]
fn java_classes_have_their_package() {
    let report = r#"<testsuite name="com.acme.AppTest" tests="2">
  <properties><property name="x" value="y"/></properties>
  <testcase name="adds()" classname="com.acme.AppTest$Inner" time="1,002.5"/>
  <testcase name="breaks" classname="com.acme.AppTest" time="0.01">
    <failure message="expected: &lt;3>" type="AssertionFailedError"><![CDATA[org.Error: expected: <3>
	at com.acme.AppTest.breaks(AppTest.java:12)]]></failure>
    <system-out><![CDATA[hello]]></system-out>
  </testcase>
</testsuite>"#;
    let cases = junit(report, Flavor::Java, &places(), None).expect("report");
    assert_eq!(
        brief(&cases),
        vec![
            one("com.acme.AppTest$Inner > adds", Status::Passed, ""),
            one(
                "com.acme.AppTest > breaks",
                Status::Failed,
                "org.Error: expected: <3>"
            ),
        ]
    );
    assert_eq!(cases[0].path, ["AppTest", "Inner", "adds"]);
    assert_eq!(cases[0].seconds, Some(1002.5));
    assert!(cases[1].message.ends_with("hello"));
}

#[test]
fn a_report_cut_short_gives_what_it_has() {
    let report = r#"<testsuites><testsuite name="x"><testcase name="a" file="a.js"/>"#;
    let cases = junit(report, Flavor::Nested, &places(), None).expect("report");
    assert_eq!(cases.len(), 1);
}

#[test]
fn a_name_of_the_source_takes_the_ones_made_from_it() {
    assert!(same_name("test_small", "test_small[5]", false));
    assert!(same_name("small", "small(int)[1]", false));
    assert!(!same_name("test_small", "test_smaller", false));
    assert!(same_name("each %s (x)", "each 1 (x)", true));
    assert!(same_name("with ${n}", "with a b", true));
    assert!(!same_name("each %s", "other 1", true));
    let path = |names: &[&str]| names.iter().map(|n| n.to_string()).collect::<Vec<_>>();
    assert!(belongs(&path(&["math", "adds"]), &path(&["math"]), false));
    assert!(!belongs(&path(&["math"]), &path(&["math", "adds"]), false));
}

#[test]
fn colors_go() {
    assert_eq!(plain("\u{1b}[1;31mred\u{1b}[0m\r\n"), "red\n");
}

#[test]
fn go_test_json_gives_the_cases_and_the_output() {
    let module = std::env::temp_dir().join(format!("atelier-go-report-{}", std::process::id()));
    let package = module.join("store");
    fs_write(
        &package.join("store_test.go"),
        "package store\n\nfunc TestAdd(t *testing.T) {\n}\n",
    );
    let mut go = GoTest::new(module.clone(), "example.com/app".into());
    assert_eq!(go.package_dir("example.com/app/store"), package);
    assert_eq!(go.package_dir("example.com/app"), module);

    let start = go.line(r#"{"Action":"run","Package":"example.com/app/store","Test":"TestAdd"}"#);
    assert_eq!(start, GoLine::default());
    let run = go.line(r#"{"Action":"output","Package":"example.com/app/store","Test":"TestAdd","Output":"=== RUN   TestAdd\n"}"#);
    assert_eq!(run.shown.as_deref(), Some("=== RUN   TestAdd"));
    go.line(r#"{"Action":"output","Package":"example.com/app/store","Test":"TestAdd","Output":"    store_test.go:4: wrong total\n"}"#);
    let ended = go.line(
        r#"{"Action":"fail","Package":"example.com/app/store","Test":"TestAdd","Elapsed":0.01}"#,
    );
    let case = ended.case.expect("case");
    assert_eq!(case.shown, vec!["store", "TestAdd"]);
    assert_eq!(case.path, vec!["TestAdd"]);
    assert_eq!(case.status, Status::Failed);
    assert_eq!(case.message, "store_test.go:4: wrong total");
    assert_eq!(case.file, Some(package.join("store_test.go")));
    assert_eq!(case.line, Some(2));
    assert_eq!(case.seconds, Some(0.01));

    let sub = go.line(
        r#"{"Action":"pass","Package":"example.com/app/store","Test":"TestAdd/one","Elapsed":0}"#,
    );
    assert_eq!(
        sub.case.expect("case").shown,
        vec!["store", "TestAdd", "one"]
    );
    // What is not an event is shown as it is.
    assert_eq!(
        go.line("# example.com/app").shown.as_deref(),
        Some("# example.com/app")
    );
    let _ = std::fs::remove_dir_all(&module);
}

fn fs_write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().expect("folder")).expect("folder");
    std::fs::write(path, text).expect("file");
}

#[test]
fn dotnet_writes_a_trx_report() {
    let report = "\u{feff}<?xml version=\"1.0\" encoding=\"utf-8\"?>
<TestRun xmlns=\"http://microsoft.com/schemas/VisualStudio/TeamTest/2010\">
  <Results>
    <UnitTestResult testId=\"1\" testName=\"Acme.CalcTests.Adds\" outcome=\"Passed\" duration=\"00:00:01.5000000\" />
    <UnitTestResult testId=\"2\" testName=\"Acme.CalcTests.Many(n: 2)\" outcome=\"Failed\" duration=\"00:00:00.0100000\">
      <Output>
        <ErrorInfo>
          <Message>Assert.Equal() Failure</Message>
          <StackTrace>at Acme.CalcTests.Many(Int32 n) in CalcTests.cs:line 12</StackTrace>
        </ErrorInfo>
      </Output>
    </UnitTestResult>
    <UnitTestResult testId=\"3\" testName=\"Skipped\" outcome=\"NotExecuted\" />
  </Results>
  <TestDefinitions>
    <UnitTest name=\"Acme.CalcTests.Adds\" id=\"1\"><TestMethod className=\"Acme.CalcTests\" name=\"Adds\" /></UnitTest>
    <UnitTest name=\"Acme.CalcTests.Many(n: 2)\" id=\"2\"><TestMethod className=\"Acme.CalcTests\" name=\"Many\" /></UnitTest>
    <UnitTest name=\"Skipped\" id=\"3\"><TestMethod className=\"Acme.Outer+Inner, Acme.Tests, Version=1.0\" name=\"Skipped\" /></UnitTest>
  </TestDefinitions>
</TestRun>";
    let cases = trx(report).expect("report");
    assert_eq!(
        brief(&cases),
        vec![
            one("Acme.CalcTests > Adds", Status::Passed, ""),
            one(
                "Acme.CalcTests > Many(n: 2)",
                Status::Failed,
                "Assert.Equal() Failure"
            ),
            one("Acme.Outer+Inner > Skipped", Status::Skipped, ""),
        ]
    );
    assert_eq!(cases[0].seconds, Some(1.5));
    assert_eq!(cases[1].path, ["CalcTests", "Many(n: 2)"]);
    assert_eq!(cases[1].id, "Acme.CalcTests.Many");
    assert!(belongs(
        &cases[1].path,
        &["CalcTests".into(), "Many".into()],
        true
    ));
    assert_eq!(cases[2].path, ["Outer", "Inner", "Skipped"]);
    assert!(cases[1].message.contains("line 12"));
}

#[test]
fn ctest_names_the_tests_of_googletest_by_their_suite() {
    let report = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="host" tests="3" failures="1" disabled="0" skipped="0" hostname="" time="0" timestamp="2026-01-01T00:00:00">
  <testcase name="Math.Adds" classname="Math.Adds" time="0.01" status="run">
    <system-out>[ OK ] Math.Adds</system-out>
  </testcase>
  <testcase name="Math.Breaks" classname="Math.Breaks" time="0.02" status="fail">
    <failure message="Failed"/>
    <system-out>expected 3</system-out>
  </testcase>
  <testcase name="smoke" classname="smoke" time="0" status="run"/>
</testsuite>"#;
    let file = places().dir.join("math_test.cpp");
    let cases = junit(report, Flavor::Ctest, &places(), Some(&file)).expect("report");
    assert_eq!(
        brief(&cases),
        vec![
            one("Math > Adds", Status::Passed, "[ OK ] Math.Adds"),
            one("Math > Breaks", Status::Failed, "Failed"),
            one("smoke", Status::Passed, ""),
        ]
    );
    assert_eq!(cases[1].path, ["Math", "Breaks"]);
    assert_eq!(cases[1].id, "Math.Breaks");
    assert_eq!(cases[0].file.as_deref(), Some(file.as_path()));
}

#[test]
fn googletest_writes_the_file_and_the_line() {
    let report = r#"<testsuites tests="2" failures="1" name="AllTests">
  <testsuite name="Math" tests="2">
    <testcase name="Adds" file="src/math_test.cpp" line="3" status="run" result="completed" time="0" classname="Math"/>
    <testcase name="Breaks" file="src/math_test.cpp" line="7" status="run" result="completed" time="0.001" classname="Math">
      <failure message="src/math_test.cpp:8&#x0A;Expected equality" type=""><![CDATA[src/math_test.cpp:8
Expected equality]]></failure>
    </testcase>
  </testsuite>
</testsuites>"#;
    let cases = junit(report, Flavor::Gtest, &places(), None).expect("report");
    assert_eq!(
        brief(&cases),
        vec![
            one("Math > Adds", Status::Passed, ""),
            one("Math > Breaks", Status::Failed, "src/math_test.cpp:8"),
        ]
    );
    assert_eq!(cases[1].id, "Math.Breaks");
    assert_eq!(cases[1].line, Some(6));
    assert_eq!(cases[1].file, Some(places().path("src/math_test.cpp")));
}
