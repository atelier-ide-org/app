//! Run with Coverage: the command of a run of tests, or of a run configuration, changed so that
//! it measures which lines ran and writes a report the IDE then reads.

use super::{Spec, parse::Format};
use crate::features::testing::command::{Plan, Report, report_file};
use std::path::{Path, PathBuf};

/// A program on the PATH (with the extensions of Windows), or in the folder of the programs
/// Cargo installs.
pub fn installed(name: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    if let Some(cargo) = std::env::var_os("CARGO_HOME") {
        dirs.push(PathBuf::from(cargo).join("bin"));
    }
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        dirs.push(PathBuf::from(home).join(".cargo").join("bin"));
    }
    let names: Vec<String> = if cfg!(windows) {
        ["exe", "cmd", "bat"]
            .iter()
            .map(|e| format!("{name}.{e}"))
            .collect()
    } else {
        vec![name.to_string()]
    };
    dirs.iter()
        .flat_map(|d| names.iter().map(move |n| d.join(n)))
        .find(|p| p.is_file())
}

/// cargo-llvm-cov, which `cargo llvm-cov` runs: an error that says how to install it.
fn llvm_cov(root: &Path) -> Result<(), String> {
    // A project of WSL has the programs of its distribution, which are not looked for here.
    if crate::wsl::parse(root).is_some() || installed("cargo-llvm-cov").is_some() {
        Ok(())
    } else {
        Err(tr!("coverage.no_llvm_cov").into())
    }
}

/// A package of `node_modules` in `dir` or above.
fn node_module(dir: &Path, name: &str) -> bool {
    dir.ancestors()
        .any(|d| d.join("node_modules").join(name).is_dir())
}

/// A report file in the temporary folder, for the runner and for the IDE (they differ in WSL).
fn report(root: &Path, extension: &str) -> (String, PathBuf) {
    let (given, read) = report_file(root, extension);
    let _ = std::fs::remove_file(&read);
    let _ = std::fs::remove_dir_all(&read);
    (given, read)
}

/// The report of the runs with coverage of a run configuration: always the same file for a
/// project, so that the command, and the temporary configuration made for it, stay the same.
fn run_report(root: &Path, extension: &str) -> (String, PathBuf) {
    use std::hash::BuildHasher;
    if crate::wsl::parse(root).is_some() {
        return report(root, extension);
    }
    let hash = foldhash::fast::FixedState::with_seed(0).hash_one(root);
    let read = std::env::temp_dir().join(format!("atelier-coverage-{hash:x}.{extension}"));
    let _ = std::fs::remove_file(&read);
    let _ = std::fs::remove_dir_all(&read);
    (read.to_string_lossy().into_owned(), read)
}

fn spec(reports: Vec<PathBuf>, format: Format, base: &Path, hint: &str) -> Spec {
    Spec {
        reports,
        format,
        base: base.to_path_buf(),
        hint: hint.to_string(),
    }
}

/// Changes the command of a run of tests so that it measures the coverage: the report it will
/// write. An error when the runner cannot, or its tool is not installed.
pub fn test_plan(plan: &mut Plan, root: &Path) -> Result<Spec, String> {
    let dir = plan.places.dir.clone();
    let program = plan.program.clone();
    let first = plan.args.first().cloned().unwrap_or_default();
    if program == "cargo" && first == "test" {
        llvm_cov(root)?;
        let (given, read) = report(root, "info");
        let mut args = vec![
            "llvm-cov".to_string(),
            "--lcov".into(),
            "--output-path".into(),
        ];
        args.push(given);
        args.extend(plan.args.drain(1..));
        plan.args = args;
        return Ok(spec(
            vec![read],
            Format::Lcov,
            &dir,
            tr!("coverage.no_llvm_cov"),
        ));
    }
    if program == "node" && first.ends_with("vitest.mjs") {
        let provider = ["@vitest/coverage-v8", "@vitest/coverage-istanbul"]
            .iter()
            .any(|p| node_module(&dir, p));
        if !provider {
            return Err(tr!("coverage.no_vitest_provider").into());
        }
        let (given, read) = report(root, "d");
        let at = plan.args.len().min(2);
        plan.args.splice(
            at..at,
            [
                "--coverage.enabled=true".to_string(),
                "--coverage.reporter=lcov".into(),
                format!("--coverage.reportsDirectory={given}"),
            ],
        );
        let hint = tr!("coverage.no_vitest_provider");
        return Ok(spec(vec![read.join("lcov.info")], Format::Lcov, &dir, hint));
    }
    if program == "node" && first.ends_with("jest.js") {
        let (given, read) = report(root, "d");
        plan.args.splice(
            1..1,
            [
                "--coverage".to_string(),
                "--coverageReporters=lcov".into(),
                format!("--coverageDirectory={given}"),
            ],
        );
        let hint = tr!("coverage.no_report");
        return Ok(spec(vec![read.join("lcov.info")], Format::Lcov, &dir, hint));
    }
    if program == "node" && first == "--test" {
        // The test runner of Node.js measures the coverage itself (Node.js 20 and later).
        let (given, read) = report(root, "info");
        plan.args.splice(
            1..1,
            [
                "--experimental-test-coverage".to_string(),
                "--test-reporter=lcov".into(),
                format!("--test-reporter-destination={given}"),
            ],
        );
        let hint = tr!("coverage.node_too_old");
        return Ok(spec(vec![read], Format::Lcov, &dir, hint));
    }
    if program == "bun" && first == "test" {
        let (given, read) = report(root, "d");
        plan.args.extend([
            "--coverage".to_string(),
            "--coverage-reporter=lcov".into(),
            format!("--coverage-dir={given}"),
        ]);
        let hint = tr!("coverage.no_report");
        return Ok(spec(vec![read.join("lcov.info")], Format::Lcov, &dir, hint));
    }
    if plan.args.get(..2) == Some(&["-m".to_string(), "pytest".to_string()][..]) {
        let (given, read) = report(root, "xml");
        plan.args.splice(
            2..2,
            [
                "--cov=.".to_string(),
                "--cov-branch".into(),
                format!("--cov-report=xml:{given}"),
            ],
        );
        let hint = tr!("coverage.no_pytest_cov");
        return Ok(spec(vec![read], Format::Cobertura, &dir, hint));
    }
    if let Report::Folders(folders) = &plan.report {
        let modules: Vec<PathBuf> = folders
            .iter()
            .filter_map(|f| f.ancestors().nth(2))
            .map(Path::to_path_buf)
            .collect();
        let maven = folders.iter().any(|f| f.ends_with("surefire-reports"));
        if maven && let Some(at) = plan.args.iter().position(|a| a == "test") {
            // JaCoCo needs no setting in the pom: its goals are named in full.
            const PLUGIN: &str = "org.jacoco:jacoco-maven-plugin";
            plan.args[at] = format!("{PLUGIN}:prepare-agent");
            plan.args.insert(at + 1, "test".into());
            plan.args.insert(at + 2, format!("{PLUGIN}:report"));
            // The report is written even when a test fails.
            plan.args
                .insert(0, "-Dmaven.test.failure.ignore=true".into());
            let reports: Vec<PathBuf> = modules
                .iter()
                .map(|m| m.join("target/site/jacoco/jacoco.xml"))
                .collect();
            for report in &reports {
                let _ = std::fs::remove_file(report);
            }
            return Ok(spec(
                reports,
                Format::Jacoco,
                &dir,
                tr!("coverage.no_report"),
            ));
        }
        if !maven {
            let jacoco = modules.iter().chain([&dir]).any(|m| {
                ["build.gradle", "build.gradle.kts"]
                    .iter()
                    .any(|b| std::fs::read_to_string(m.join(b)).is_ok_and(|t| t.contains("jacoco")))
            });
            if !jacoco {
                return Err(tr!("coverage.no_gradle_jacoco").into());
            }
            plan.args.push("jacocoTestReport".into());
            let reports: Vec<PathBuf> = modules
                .iter()
                .map(|m| m.join("build/reports/jacoco/test/jacocoTestReport.xml"))
                .collect();
            for report in &reports {
                let _ = std::fs::remove_file(report);
            }
            let hint = tr!("coverage.no_gradle_jacoco");
            return Ok(spec(reports, Format::Jacoco, &dir, hint));
        }
    }
    Err(tr!("coverage.unsupported_runner").into())
}

/// The words of a command line, split at the spaces outside quotes.
pub fn split(line: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut started = false;
    for c in line.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), c) => word.push(c),
            (None, '"' | '\'') => {
                quote = Some(c);
                started = true;
            }
            (None, c) if c.is_whitespace() => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                started = false;
            }
            (None, c) => word.push(c),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    words
}

fn quote(path: &str) -> String {
    if path.contains([' ', '\'', '"', '$', '`']) {
        format!("'{}'", path.replace('\'', "''"))
    } else {
        path.to_string()
    }
}

/// The command of a run configuration with coverage, and the report it writes. `dir` is the
/// folder it runs in. Rust (`cargo run`, `cargo test`), Node.js (`node`, `npm`, `npx`, `pnpm`,
/// `yarn`, through c8), Python (`python`, `pytest`, through coverage.py) and Maven (`mvn …
/// test`) are understood.
pub fn command_line(command: &str, dir: &Path, root: &Path) -> Result<(String, Spec), String> {
    let words = split(command.trim());
    let Some(program) = words.first() else {
        return Err(tr!("coverage.unsupported_command").into());
    };
    let rest = command
        .trim()
        .get(program.len()..)
        .unwrap_or("")
        .trim_start();
    let stem = Path::new(program)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match stem.as_str() {
        "cargo" if matches!(words.get(1).map(String::as_str), Some("run" | "test")) => {
            llvm_cov(root)?;
            let (given, read) = run_report(root, "info");
            let after = rest.get(words[1].len()..).unwrap_or("").trim_start();
            let sub = if words[1] == "run" { "run " } else { "" };
            let line = format!(
                "{program} llvm-cov {sub}--lcov --output-path {} {after}",
                quote(&given)
            );
            let hint = tr!("coverage.no_llvm_cov");
            Ok((
                line.trim_end().into(),
                spec(vec![read], Format::Lcov, dir, hint),
            ))
        }
        "node" | "npm" | "npx" | "pnpm" | "yarn" => {
            let (given, read) = run_report(root, "d");
            let line = format!(
                "npx --yes c8 --reporter=lcov --reports-dir {} {command}",
                quote(&given)
            );
            let hint = tr!("coverage.no_report");
            Ok((
                line,
                spec(vec![read.join("lcov.info")], Format::Lcov, dir, hint),
            ))
        }
        "python" | "python3" | "py" | "pytest" => {
            let (given, read) = run_report(root, "info");
            let (python, run) = if stem == "pytest" {
                ("python".to_string(), format!("-m pytest {rest}"))
            } else {
                (program.clone(), rest.to_string())
            };
            // `;` runs the second command in PowerShell as in the shells of Unix.
            let line = format!(
                "{python} -m coverage run --branch {run}; {python} -m coverage lcov -o {}",
                quote(&given)
            );
            let hint = tr!("coverage.no_coverage_py");
            Ok((line, spec(vec![read], Format::Lcov, dir, hint)))
        }
        "mvn" | "mvnw" if words.iter().any(|w| w == "test" || w == "verify") => {
            const PLUGIN: &str = "org.jacoco:jacoco-maven-plugin";
            let line = format!("{program} {PLUGIN}:prepare-agent {rest} {PLUGIN}:report");
            let report = dir.join("target/site/jacoco/jacoco.xml");
            let _ = std::fs::remove_file(&report);
            let hint = tr!("coverage.no_report");
            Ok((line, spec(vec![report], Format::Jacoco, dir, hint)))
        }
        _ => Err(tr!("coverage.unsupported_command").into()),
    }
}

#[cfg(test)]
#[path = "../../../test/features/coverage/wrap_tests.rs"]
mod tests;
