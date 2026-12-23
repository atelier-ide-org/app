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
    if program == "go" && first == "test" {
        let (given, read) = report(root, "out");
        // After `-json`, whose events the Tests window reads.
        let at = (plan.args.iter().position(|a| a == "-json")).map_or(1, |i| i + 1);
        plan.args.splice(
            at..at,
            [format!("-coverprofile={given}"), "-covermode=atomic".into()],
        );
        return Ok(spec(
            vec![read],
            Format::GoCover,
            &dir,
            tr!("coverage.no_report"),
        ));
    }
    if program == "dotnet" && first == "test" {
        return dotnet_test(plan, root);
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

/// `dotnet test` with the coverlet collector, which writes a Cobertura report in a new folder of
/// the results folder: the results of the run go to a folder of their own, the report of its
/// tests (`.trx`) with them.
fn dotnet_test(plan: &mut Plan, root: &Path) -> Result<Spec, String> {
    let dir = plan.places.dir.clone();
    if let Some(project) = plan.args.get(1)
        && !has_coverlet(&dir.join(project))
    {
        return Err(tr!("coverage.no_coverlet").into());
    }
    let (given, read) = report(root, "d");
    match plan.args.iter().position(|a| a == "--results-directory") {
        Some(at) if at + 1 < plan.args.len() => plan.args[at + 1] = given,
        _ => plan.args.extend(["--results-directory".into(), given]),
    }
    if let Report::Trx(trx) = &plan.report
        && let Some(name) = trx.file_name()
    {
        plan.report = Report::Trx(read.join(name));
    }
    plan.args
        .extend(["--collect".into(), "XPlat Code Coverage".into()]);
    let hint = tr!("coverage.no_coverlet");
    Ok(spec(vec![read], Format::Cobertura, &dir, hint))
}

/// Whether a project of tests of .NET has the coverlet collector: its `.csproj`, or a
/// `Directory.Build.props` above it, names it. A solution, or a file that cannot be read, is
/// taken as having it (its runner says otherwise).
pub fn has_coverlet(project: &Path) -> bool {
    let is_project = project
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("csproj"));
    let Some(text) = is_project
        .then(|| std::fs::read_to_string(project).ok())
        .flatten()
    else {
        return true;
    };
    let names = |text: &str| text.to_lowercase().contains("coverlet.collector");
    names(&text)
        || project.ancestors().skip(1).any(|d| {
            ["Directory.Build.props", "Directory.Build.targets"]
                .iter()
                .any(|f| std::fs::read_to_string(d.join(f)).is_ok_and(|t| names(&t)))
        })
}

/// A command line typed in the terminal, without what goes around the program: the folder it
/// runs in first (`Set-Location -LiteralPath '…'; `, `cd '…' && `), which is given back, and
/// the call operator of PowerShell (`& 'go' 'run' '.'`), whose program is quoted. The run
/// configurations made by the IDE have them.
pub fn unwrap_line(command: &str) -> (String, Option<PathBuf>, String) {
    let command = command.trim();
    let mut prefix = String::new();
    let mut folder = None;
    let mut rest = command;
    for (start, end) in [("Set-Location -LiteralPath ", "; "), ("cd ", " && ")] {
        if let Some(after) = rest.strip_prefix(start)
            && let Some((path, tail)) = after.split_once(end)
        {
            let words = split(path);
            if let [path] = words.as_slice() {
                folder = Some(PathBuf::from(path));
                prefix = rest[..rest.len() - tail.len()].to_string();
                rest = tail.trim_start();
            }
            break;
        }
    }
    let rest = match rest.strip_prefix("& ") {
        Some(call) => split(call)
            .iter()
            .map(|w| quote(w))
            .collect::<Vec<_>>()
            .join(" "),
        None => rest.to_string(),
    };
    (prefix, folder, rest)
}

/// The first word of a command line (its program, without its quotes) and the rest.
pub fn first_word(line: &str) -> (String, &str) {
    let line = line.trim_start();
    let mut quote: Option<char> = None;
    let mut end = line.len();
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, c) if c.is_whitespace() => {
                end = i;
                break;
            }
            _ => {}
        }
    }
    let word = split(&line[..end]).into_iter().next().unwrap_or_default();
    (word, line[end..].trim_start())
}

/// The last command of a line of several (`cmake --build build && ./build/app`): what goes
/// before it, with its separator, and the command.
pub fn last_command(line: &str) -> (&str, &str) {
    let mut quote: Option<char> = None;
    let mut cut = 0;
    let bytes = line.as_bytes();
    for (i, c) in line.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, ';') => cut = i + 1,
            (None, '&') if bytes.get(i + 1) == Some(&b'&') => cut = i + 2,
            _ => {}
        }
    }
    let (before, last) = line.split_at(cut);
    let trimmed = last.trim_start();
    (&line[..before.len() + last.len() - trimmed.len()], trimmed)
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

/// A string of PowerShell, always quoted (the value given to a variable of the environment).
pub fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

pub fn quote(path: &str) -> String {
    if path.contains([' ', '\'', '"', '$', '`']) {
        format!("'{}'", path.replace('\'', "''"))
    } else {
        path.to_string()
    }
}

/// The command of a run configuration with coverage, and the report it writes. `dir` is the
/// folder it runs in. Rust (`cargo run`, `cargo test`), Node.js (`node`, `npm`, `npx`, `pnpm`,
/// `yarn`, through c8), Python (`python`, `pytest`, through coverage.py), Maven (`mvn … test`),
/// Gradle (`gradle … test`, with its jacoco plugin), Go (`go test`, `go run`), .NET (`dotnet
/// test` with coverlet, `dotnet run` through dotnet-coverage) and C or C++ built by CMake
/// (`ctest`, a program of its build folder) are understood.
pub fn command_line(command: &str, dir: &Path, root: &Path) -> Result<(String, Spec), String> {
    let (prefix, folder, command) = unwrap_line(command);
    let dir = folder.map_or_else(|| dir.to_path_buf(), |f| dir.join(f));
    let (line, spec) = wrapped(&command, &dir, root)?;
    Ok((format!("{prefix}{line}"), spec))
}

fn wrapped(command: &str, dir: &Path, root: &Path) -> Result<(String, Spec), String> {
    let words = split(command.trim());
    let (program, rest) = first_word(command);
    if words.is_empty() {
        return Err(tr!("coverage.unsupported_command").into());
    }
    let program = &program;
    let stem = Path::new(program)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let sub = words.get(1).map(String::as_str);
    match stem.as_str() {
        "cargo" if matches!(sub, Some("run" | "test")) => {
            llvm_cov(root)?;
            let (given, read) = run_report(root, "info");
            let after = first_word(rest).1;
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
        "gradle" | "gradlew" if words.iter().any(|w| is_gradle_test(w)) => {
            let jacoco = ["build.gradle", "build.gradle.kts"]
                .iter()
                .any(|b| std::fs::read_to_string(dir.join(b)).is_ok_and(|t| t.contains("jacoco")));
            if !jacoco {
                return Err(tr!("coverage.no_gradle_jacoco").into());
            }
            let report = dir.join("build/reports/jacoco/test/jacocoTestReport.xml");
            let _ = std::fs::remove_file(&report);
            let line = format!("{command} jacocoTestReport");
            let hint = tr!("coverage.no_gradle_jacoco");
            Ok((line, spec(vec![report], Format::Jacoco, dir, hint)))
        }
        "go" if sub == Some("test") => {
            let (given, read) = run_report(root, "out");
            let after = first_word(rest).1;
            let line = format!(
                "{program} test -coverprofile={} -covermode=atomic {after}",
                quote(&given)
            );
            let hint = tr!("coverage.no_report");
            Ok((
                line.trim_end().into(),
                spec(vec![read], Format::GoCover, dir, hint),
            ))
        }
        "go" if sub == Some("run") => {
            let exe = if cfg!(windows) { "go.exe" } else { "go.bin" };
            let (bin, _) = run_report(root, exe);
            let (covdir, covdir_read) = run_report(root, "gocov");
            let _ = std::fs::create_dir_all(&covdir_read);
            let (profile, read) = run_report(root, "out");
            let line = go_run(&words[2..], &bin, &covdir, &profile, cfg!(windows));
            let hint = tr!("coverage.go_too_old");
            Ok((line, spec(vec![read], Format::GoCover, dir, hint)))
        }
        "dotnet" if sub == Some("test") => {
            let (given, read) = run_report(root, "d");
            let after = first_word(rest).1;
            let line = format!(
                "{program} test --collect \"XPlat Code Coverage\" --results-directory {} {after}",
                quote(&given)
            );
            let hint = tr!("coverage.no_coverlet");
            Ok((
                line.trim_end().into(),
                spec(vec![read], Format::Cobertura, dir, hint),
            ))
        }
        "dotnet" if sub == Some("run") => {
            if crate::wsl::parse(root).is_none() && installed("dotnet-coverage").is_none() {
                return Err(tr!("coverage.no_dotnet_coverage").into());
            }
            let (given, read) = run_report(root, "cobertura.xml");
            let line = dotnet_coverage(command, &given);
            let hint = tr!("coverage.no_dotnet_coverage");
            Ok((line, spec(vec![read], Format::Cobertura, dir, hint)))
        }
        _ => match super::native::command_line(command, dir, root) {
            Some(result) => result,
            None => Err(tr!("coverage.unsupported_command").into()),
        },
    }
}

/// A task of Gradle that runs the tests (`test`, `:app:test`, `check`).
fn is_gradle_test(word: &str) -> bool {
    let task = word.rsplit(':').next().unwrap_or(word);
    matches!(task, "test" | "check") && !word.starts_with('-')
}

/// The flags of `go build` that take a value in the next word.
const GO_VALUED: &[&str] = &[
    "-tags",
    "-ldflags",
    "-gcflags",
    "-asmflags",
    "-gccgoflags",
    "-mod",
    "-modfile",
    "-overlay",
    "-pgo",
    "-p",
    "-pkgdir",
    "-installsuffix",
    "-toolexec",
    "-exec",
    "-C",
    "-o",
];

/// The words after `go run` (or `go build`): its flags, its package (or its files), the
/// arguments of the program.
pub fn go_parts(words: &[String]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut flags = Vec::new();
    let mut i = 0;
    while let Some(word) = words.get(i).filter(|w| w.starts_with('-')) {
        let skip_value = GO_VALUED.contains(&word.as_str());
        // `-exec` and `-o` are for `go run` and `go build` themselves.
        let keep = !matches!(word.split('=').next(), Some("-exec" | "-o"));
        if keep {
            flags.push(word.clone());
        }
        i += 1;
        if skip_value && let Some(value) = words.get(i) {
            if keep {
                flags.push(value.clone());
            }
            i += 1;
        }
    }
    let mut packages = Vec::new();
    if let Some(first) = words.get(i) {
        packages.push(first.clone());
        i += 1;
        if first.ends_with(".go") {
            while let Some(file) = words.get(i).filter(|w| w.ends_with(".go")) {
                packages.push(file.clone());
                i += 1;
            }
        }
    } else {
        packages.push(".".into());
    }
    (flags, packages, words[i.min(words.len())..].to_vec())
}

/// `go run` with coverage (Go 1.20 and later): the program built with `-cover`, run with
/// `GOCOVERDIR`, then its counters turned into a cover profile.
pub fn go_run(words: &[String], bin: &str, covdir: &str, profile: &str, windows: bool) -> String {
    let (flags, packages, args) = go_parts(words);
    let quoted = |words: &[String]| {
        words
            .iter()
            .map(|w| format!(" {}", quote(w)))
            .collect::<String>()
    };
    let env = literal(covdir);
    let (bin, covdir, profile) = (quote(bin), quote(covdir), quote(profile));
    let build = format!(
        "go build -cover -covermode=atomic -o {bin}{}{}",
        quoted(&flags),
        quoted(&packages)
    );
    let report = format!("go tool covdata textfmt -i {covdir} -o {profile}");
    let args = quoted(&args);
    if windows {
        format!(
            "{build}; $env:GOCOVERDIR={env}; & {bin}{args}; Remove-Item Env:GOCOVERDIR; {report}"
        )
    } else {
        format!("{build} && GOCOVERDIR={env} {bin}{args}; {report}")
    }
}

/// `dotnet run` under dotnet-coverage, which writes a Cobertura report of the program.
pub fn dotnet_coverage(command: &str, report: &str) -> String {
    format!(
        "dotnet-coverage collect -f cobertura -o {} {}",
        quote(report),
        literal(command)
    )
}

#[cfg(test)]
#[path = "../../../test/features/coverage/wrap_tests.rs"]
mod tests;
