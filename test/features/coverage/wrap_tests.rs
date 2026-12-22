use super::*;
use crate::features::testing::report::Places;

fn plan(program: &str, args: &[&str]) -> Plan {
    Plan {
        program: program.into(),
        args: args.iter().map(|a| a.to_string()).collect(),
        env: Vec::new(),
        live: crate::features::testing::command::Live::None,
        report: Report::None,
        places: Places {
            dir: PathBuf::from("/p"),
            root: PathBuf::from("/p"),
        },
        only: None,
        coverage: None,
        before: Vec::new(),
    }
}

#[test]
fn the_words_of_a_command_keep_what_is_quoted() {
    assert_eq!(
        split(r#"node "my file.js" --flag 'a b' """#),
        ["node", "my file.js", "--flag", "a b", ""]
    );
}

#[test]
fn the_test_runner_of_node_writes_lcov_itself() {
    let mut plan = plan("node", &["--test", "--test-reporter=spec", "a.test.js"]);
    let spec = test_plan(&mut plan, Path::new("/p")).unwrap();
    assert_eq!(plan.args[1], "--experimental-test-coverage");
    assert_eq!(plan.args[2], "--test-reporter=lcov");
    assert!(plan.args[3].starts_with("--test-reporter-destination="));
    assert_eq!(plan.args.last().unwrap(), "a.test.js");
    assert_eq!(spec.format, Format::Lcov);
    assert_eq!(spec.reports.len(), 1);
}

#[test]
fn jest_takes_its_options_before_the_paths_of_the_files() {
    let mut plan = plan(
        "node",
        &[
            "/n/jest/bin/jest.js",
            "--json",
            "--runTestsByPath",
            "a.test.js",
        ],
    );
    let spec = test_plan(&mut plan, Path::new("/p")).unwrap();
    assert_eq!(plan.args[1], "--coverage");
    assert_eq!(plan.args[2], "--coverageReporters=lcov");
    assert_eq!(plan.args.last().unwrap(), "a.test.js");
    assert!(spec.reports[0].ends_with("lcov.info"));
}

#[test]
fn pytest_writes_a_cobertura_report_with_pytest_cov() {
    let mut plan = plan("python", &["-m", "pytest", "-v", "tests/test_a.py"]);
    let spec = test_plan(&mut plan, Path::new("/p")).unwrap();
    assert_eq!(&plan.args[..4], ["-m", "pytest", "--cov=.", "--cov-branch"]);
    assert!(plan.args[4].starts_with("--cov-report=xml:"));
    assert_eq!(spec.format, Format::Cobertura);
}

#[test]
fn maven_runs_the_goals_of_jacoco_around_the_tests() {
    let mut plan = plan("mvn", &["-B", "test"]);
    plan.report = Report::Folders(vec![PathBuf::from("/p/m/target/surefire-reports")]);
    let spec = test_plan(&mut plan, Path::new("/p")).unwrap();
    assert_eq!(
        plan.args,
        [
            "-Dmaven.test.failure.ignore=true",
            "-B",
            "org.jacoco:jacoco-maven-plugin:prepare-agent",
            "test",
            "org.jacoco:jacoco-maven-plugin:report"
        ]
    );
    assert_eq!(
        spec.reports,
        [PathBuf::from("/p/m/target/site/jacoco/jacoco.xml")]
    );
    assert_eq!(spec.format, Format::Jacoco);
}

#[test]
fn a_runner_without_coverage_says_so() {
    let mut plan = plan("deno", &["test"]);
    assert!(test_plan(&mut plan, Path::new("/p")).is_err());
}

#[test]
fn run_configurations_of_node_and_python_are_wrapped() {
    let root = Path::new("/p");
    let (line, spec) = command_line("npm run start", root, root).unwrap();
    assert!(line.starts_with("npx --yes c8 --reporter=lcov --reports-dir "));
    assert!(line.ends_with(" npm run start"));
    assert!(spec.reports[0].ends_with("lcov.info"));
    let (line, spec) = command_line("python app.py --port 1", root, root).unwrap();
    assert!(line.starts_with(
        "python -m coverage run --branch app.py --port 1; python -m coverage lcov -o "
    ));
    assert_eq!(spec.format, Format::Lcov);
    let (line, _) = command_line("pytest -x", root, root).unwrap();
    assert!(line.starts_with("python -m coverage run --branch -m pytest -x;"));
    let (line, spec) = command_line("mvn -q test", root, root).unwrap();
    assert_eq!(
        line,
        "mvn org.jacoco:jacoco-maven-plugin:prepare-agent -q test org.jacoco:jacoco-maven-plugin:report"
    );
    assert_eq!(spec.format, Format::Jacoco);
    assert!(command_line("make all", root, root).is_err());
    assert!(command_line("", root, root).is_err());
}

#[test]
fn the_report_of_a_run_configuration_is_the_same_each_time() {
    let root = Path::new("/p");
    let (first, _) = command_line("node a.js", root, root).unwrap();
    let (second, _) = command_line("node a.js", root, root).unwrap();
    assert_eq!(first, second);
}

fn words(line: &str) -> Vec<String> {
    split(line)
}

#[test]
fn go_test_writes_a_cover_profile_after_its_events() {
    let mut plan = plan("go", &["test", "-json", "-run", "^TestA$", "./calc"]);
    let spec = test_plan(&mut plan, Path::new("/p")).unwrap();
    assert_eq!(plan.args[1], "-json");
    assert!(plan.args[2].starts_with("-coverprofile="));
    assert_eq!(plan.args[3], "-covermode=atomic");
    assert_eq!(plan.args.last().unwrap(), "./calc");
    assert_eq!(spec.format, Format::GoCover);
}

#[test]
fn dotnet_test_collects_with_coverlet_in_a_folder_of_its_own() {
    let mut plan = plan(
        "dotnet",
        &[
            "test",
            "tests/Calc.Tests.csproj",
            "--logger",
            "trx;LogFileName=r.trx",
            "--results-directory",
            "/tmp",
        ],
    );
    plan.report = Report::Trx(PathBuf::from("/tmp/r.trx"));
    let spec = test_plan(&mut plan, Path::new("/p")).unwrap();
    assert_ne!(plan.args[5], "/tmp");
    assert_eq!(
        &plan.args[plan.args.len() - 2..],
        ["--collect", "XPlat Code Coverage"]
    );
    let Report::Trx(trx) = &plan.report else {
        panic!("{:?}", plan.report);
    };
    assert_eq!(trx.parent(), Some(spec.reports[0].as_path()));
    assert!(trx.ends_with("r.trx"));
    assert_eq!(spec.format, Format::Cobertura);
}

#[test]
fn a_project_of_tests_without_coverlet_is_told_to_add_it() {
    let dir = std::env::temp_dir().join(format!("atelier-coverlet-check-{}", std::process::id()));
    let tests = dir.join("tests");
    std::fs::create_dir_all(&tests).unwrap();
    let project = tests.join("T.csproj");
    std::fs::write(&project, "<Project><ItemGroup /></Project>").unwrap();
    assert!(!has_coverlet(&project));
    std::fs::write(
        dir.join("Directory.Build.props"),
        r#"<Project><ItemGroup><PackageReference Include="coverlet.collector" /></ItemGroup></Project>"#,
    )
    .unwrap();
    assert!(has_coverlet(&project));
    assert!(has_coverlet(&dir.join("All.sln")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_lines_the_ide_makes_are_unwrapped() {
    let (prefix, folder, rest) =
        unwrap_line(r"Set-Location -LiteralPath 'C:\p\cmd'; & 'go' 'run' '.'");
    assert_eq!(prefix, r"Set-Location -LiteralPath 'C:\p\cmd'; ");
    assert_eq!(folder, Some(PathBuf::from(r"C:\p\cmd")));
    assert_eq!(rest, "go run .");
    let (prefix, folder, rest) = unwrap_line("cd '/p/cmd' && go run .");
    assert_eq!(prefix, "cd '/p/cmd' && ");
    assert_eq!(folder, Some(PathBuf::from("/p/cmd")));
    assert_eq!(rest, "go run .");
    assert_eq!(
        unwrap_line("npm start"),
        (String::new(), None, "npm start".into())
    );
}

#[test]
fn the_first_word_and_the_last_command_of_a_line() {
    assert_eq!(first_word("'my go' run ."), ("my go".to_string(), "run ."));
    assert_eq!(first_word("go"), ("go".to_string(), ""));
    assert_eq!(
        last_command("cmake --build build && ./build/app --x 'a;b'"),
        ("cmake --build build && ", "./build/app --x 'a;b'")
    );
    assert_eq!(last_command("make; ./app"), ("make; ", "./app"));
    assert_eq!(last_command("./app"), ("", "./app"));
}

#[test]
fn go_test_and_go_run_configurations_are_measured() {
    let root = Path::new("/p");
    let (line, spec) = command_line("go test ./...", root, root).unwrap();
    assert!(line.starts_with("go test -coverprofile="), "{line}");
    assert!(line.ends_with(" -covermode=atomic ./..."), "{line}");
    assert_eq!(spec.format, Format::GoCover);
    let (line, spec) = command_line("go run . --port 1", root, root).unwrap();
    assert!(
        line.starts_with("go build -cover -covermode=atomic -o "),
        "{line}"
    );
    assert!(line.contains("go tool covdata textfmt -i "), "{line}");
    assert_eq!(spec.format, Format::GoCover);
    let (line, _) = command_line(
        r"Set-Location -LiteralPath '/p/cmd'; & 'go' 'test' '.'",
        root,
        root,
    )
    .unwrap();
    assert!(
        line.starts_with("Set-Location -LiteralPath '/p/cmd'; go test -coverprofile="),
        "{line}"
    );
}

#[test]
fn the_words_of_go_run_are_its_flags_its_package_and_the_arguments() {
    let (flags, packages, args) = go_parts(&words("-tags x -o out main.go util.go --port 1"));
    assert_eq!(flags, ["-tags", "x"]);
    assert_eq!(packages, ["main.go", "util.go"]);
    assert_eq!(args, ["--port", "1"]);
    let (flags, packages, args) = go_parts(&[]);
    assert!(flags.is_empty() && args.is_empty());
    assert_eq!(packages, ["."]);
}

#[test]
fn go_run_builds_with_cover_and_writes_the_counters_as_a_profile() {
    let words = words("-tags x . a");
    assert_eq!(
        go_run(&words, "/t/b", "/t/c", "/t/p", false),
        "go build -cover -covermode=atomic -o /t/b -tags x . && GOCOVERDIR='/t/c' /t/b a; \
         go tool covdata textfmt -i /t/c -o /t/p"
    );
    assert_eq!(
        go_run(&words, "/t/b", "/t/c", "/t/p", true),
        "go build -cover -covermode=atomic -o /t/b -tags x .; $env:GOCOVERDIR='/t/c'; & /t/b a; \
         Remove-Item Env:GOCOVERDIR; go tool covdata textfmt -i /t/c -o /t/p"
    );
}

#[test]
fn dotnet_configurations_are_measured_with_coverlet_or_dotnet_coverage() {
    let root = Path::new("/p");
    let (line, spec) = command_line("dotnet test src/T.csproj", root, root).unwrap();
    assert!(
        line.starts_with("dotnet test --collect \"XPlat Code Coverage\" --results-directory "),
        "{line}"
    );
    assert!(line.ends_with(" src/T.csproj"), "{line}");
    assert_eq!(spec.format, Format::Cobertura);
    assert_eq!(
        dotnet_coverage("dotnet run --project 'a b'", "/t/r.xml"),
        "dotnet-coverage collect -f cobertura -o /t/r.xml 'dotnet run --project ''a b'''"
    );
}

#[test]
fn gradle_runs_the_report_of_jacoco_after_the_tests() {
    let dir = std::env::temp_dir().join(format!("atelier-gradle-jacoco-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    assert!(command_line("gradle test", &dir, &dir).is_err());
    std::fs::write(
        dir.join("build.gradle.kts"),
        "plugins { kotlin(\"jvm\"); jacoco }",
    )
    .unwrap();
    let (line, spec) = command_line("./gradlew :app:test", &dir, &dir).unwrap();
    assert_eq!(line, "./gradlew :app:test jacocoTestReport");
    assert!(spec.reports[0].ends_with("jacocoTestReport.xml"));
    assert_eq!(spec.format, Format::Jacoco);
    assert!(command_line("gradle run", &dir, &dir).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}
