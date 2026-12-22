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
