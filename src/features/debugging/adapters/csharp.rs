//! Debugging C# with netcoredbg, Samsung's adapter for .NET: the project of a `dotnet run`, or
//! of the active file, is built in Debug with `dotnet build`, and its assembly
//! (`bin/Debug/<framework>/<name>.dll`) launched under the debugger. netcoredbg is the one of the
//! PATH, else downloaded the first time.
//!
//! The tests run in a host `dotnet test` starts: with `VSTEST_HOST_DEBUG=1` the host waits for a
//! debugger and `dotnet test` writes its number (`Process Id: 4242, Name: testhost`), which
//! netcoredbg attaches to. The host goes on by itself once a debugger is attached
//! (`VSTEST_DEBUG_NOBP=1`: without stopping in the code of vstest first). `dotnet test` runs for
//! the whole session, which shows what it writes and ends with it.

use super::{Adapter, Connection, Start, companion, install, text};
use crate::features::testing::command::{Request, plan as test_plan};
use crate::languages::csharp;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

/// What a `dotnet run` debugs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    /// The project of `--project`, from the folder of the command; none: the one of the folder.
    pub project: Option<String>,
    /// The arguments of the program, after `--`.
    pub args: Vec<String>,
}

pub fn is_program(name: &str) -> bool {
    name == "dotnet"
}

/// The options of `dotnet run` that take the next word as their value.
const WITH_VALUE: [&str; 12] = [
    "-c",
    "--configuration",
    "-f",
    "--framework",
    "-r",
    "--runtime",
    "--launch-profile",
    "-a",
    "--arch",
    "--os",
    "-v",
    "--verbosity",
];

/// Reads `dotnet run …`, cut into words. The error is a message for the user.
pub fn parse(words: &[String]) -> Result<Plan, String> {
    if words.get(1).map(String::as_str) != Some("run") {
        return Err(super::unsupported(words));
    }
    let mut plan = Plan::default();
    let mut rest = words[2..].iter();
    while let Some(word) = rest.next() {
        match word.as_str() {
            "--" => {
                plan.args.extend(rest.by_ref().cloned());
                break;
            }
            "-p" | "--project" => plan.project = rest.next().cloned(),
            w if w.starts_with("--project=") => plan.project = Some(w[10..].to_string()),
            w if WITH_VALUE.contains(&w) => {
                rest.next();
            }
            _ => {}
        }
    }
    Ok(plan)
}

/// The first framework a project builds for (`<TargetFramework>`, `<TargetFrameworks>`).
pub fn target_framework(project: &str) -> Option<String> {
    ["TargetFramework", "TargetFrameworks"]
        .iter()
        .find_map(|tag| {
            let open = format!("<{tag}>");
            let start = project.find(&open)? + open.len();
            let end = start + project[start..].find('<')?;
            let first = project[start..end].split(';').next()?.trim();
            (!first.is_empty()).then(|| first.to_string())
        })
}

/// The name of the assembly of a project: its `<AssemblyName>`, else the name of the file.
pub fn assembly_name(project: &str, stem: &str) -> String {
    let open = "<AssemblyName>";
    project
        .find(open)
        .map(|at| &project[at + open.len()..])
        .and_then(|rest| rest.find('<').map(|end| rest[..end].trim().to_string()))
        .filter(|name| !name.is_empty() && !name.contains('$'))
        .unwrap_or_else(|| stem.to_string())
}

/// Where `dotnet build` writes the assembly of a project in Debug: in the folder of its
/// framework, else in the first folder of `bin/Debug` that has it.
pub fn assembly(project: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(project).unwrap_or_default();
    let stem = project.file_stem()?.to_string_lossy();
    let name = format!("{}.dll", assembly_name(&text, &stem));
    let debug = project.parent()?.join("bin").join("Debug");
    if let Some(framework) = target_framework(&text) {
        let path = debug.join(framework).join(&name);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&debug)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .collect();
    dirs.sort();
    dirs.into_iter()
        .map(|d| d.join(&name))
        .find(|p| p.is_file())
}

/// The `launch` request of netcoredbg for an assembly.
pub fn launch(title: &str, assembly: &Path, args: &[String], cwd: &Path, env: Value) -> Value {
    json!({
        "type": "coreclr",
        "request": "launch",
        "name": title,
        "program": text(assembly),
        "args": args,
        "cwd": text(cwd),
        "env": env,
        "console": "internalConsole",
        "stopAtEntry": false,
        "justMyCode": true,
    })
}

/// The `attach` request of netcoredbg for the host of the tests.
pub fn attach(title: &str, pid: u32) -> Value {
    json!({
        "type": "coreclr",
        "request": "attach",
        "name": title,
        "processId": pid,
        "justMyCode": true,
    })
}

/// Whether a command is a `dotnet test`.
pub fn is_test(words: &[String]) -> bool {
    words.first().is_some_and(|w| is_program(w)) && words.get(1).map(String::as_str) == Some("test")
}

/// The number of the host of the tests, from the line where `dotnet test` writes it:
/// `Process Id: 4242, Name: testhost` (its words translated in some languages).
pub fn test_host(line: &str) -> Option<u32> {
    if !line.to_lowercase().contains("testhost") {
        return None;
    }
    let (_, after) = line.split_once(':')?;
    let digits: String = (after.trim_start().chars())
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().ok().filter(|pid| *pid != 0)
}

/// The variables that make the host of the tests wait for a debugger, and go on without
/// stopping once it came.
pub const TEST_HOST_ENV: [(&str, &str); 2] =
    [("VSTEST_HOST_DEBUG", "1"), ("VSTEST_DEBUG_NOBP", "1")];

/// The arguments of `dotnet test` to debug: those of the run, the results of each test written
/// in the output, and the first framework of a project made for several, whose host is the one
/// attached to (the others would wait for a debugger).
pub fn test_args(args: &[String], frameworks: Option<&str>) -> Vec<String> {
    let mut all = args.to_vec();
    all.extend(["--logger".into(), "console;verbosity=normal".into()]);
    let chosen = all.iter().any(|a| a == "-f" || a == "--framework");
    if let Some(first) = frameworks
        .and_then(|list| list.split(';').map(str::trim).find(|f| !f.is_empty()))
        .filter(|_| !chosen)
    {
        all.extend(["--framework".into(), first.to_string()]);
    }
    all
}

/// The frameworks of a project made for several (`<TargetFrameworks>`).
fn frameworks(project: &Path) -> Option<String> {
    let text = std::fs::read_to_string(project).ok()?;
    let open = "<TargetFrameworks>";
    let start = text.find(open)? + open.len();
    let end = start + text[start..].find('<')?;
    Some(text[start..end].to_string())
}

/// netcoredbg: the one of the PATH, else the one of the IDE, downloaded the first time.
fn netcoredbg(progress: &dyn Fn(String)) -> Result<PathBuf, String> {
    match super::on_path("netcoredbg") {
        Some(found) => Ok(found),
        None => install::netcoredbg(progress),
    }
}

/// The project of a file of C#: the nearest one that makes a program.
/// A test is debugged when the project holds tests: the one of `line`, the 0-based line of the
/// caret.
pub(super) fn prepare_file(
    mut start: Start,
    file: &Path,
    line: Option<usize>,
) -> Result<Adapter, String> {
    let project = csharp::project_of(file, start.root)
        .ok_or_else(|| tr!("debugging.adapters.no_dotnet_project").to_string())?;
    if !csharp::runnable(&project) {
        return prepare_tests(&start, file, &project, line);
    }
    if let Some(dir) = project.parent() {
        start.dir = dir.to_path_buf();
    }
    prepare(&start, project, &[])
}

/// The test of the caret in a file of a project of tests, else the tests of the file.
fn prepare_tests(
    start: &Start,
    file: &Path,
    project: &Path,
    line: Option<usize>,
) -> Result<Adapter, String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let picks = super::test_picks(file, "cs", &text, line);
    if picks.is_empty() {
        return Err(tr!("debugging.adapters.dotnet_tests").into());
    }
    let request = Request {
        root: start.root.to_path_buf(),
        near: Some(file.to_path_buf()),
        picks,
        title: start.title.clone(),
        coverage: false,
    };
    let plan = test_plan(&request)?;
    let args = test_args(&plan.args, frameworks(project).as_deref());
    let env = super::test_env(&plan, start.root);
    debug_tests(start, &plan.program, &args, &plan.places.dir, env)
}

/// A `dotnet test` of a run configuration, as it is typed.
pub(super) fn prepare_test_command(start: &Start, words: &[String]) -> Result<Adapter, String> {
    let mut env = super::environment(start.root);
    env.extend(start.env.iter().cloned());
    let args = test_args(&words[1..], None);
    debug_tests(start, &words[0], &args, &start.dir, env)
}

/// Starts `dotnet test` with a host that waits for a debugger, and attaches netcoredbg to it.
fn debug_tests(
    start: &Start,
    program: &str,
    args: &[String],
    dir: &Path,
    mut env: Vec<(String, String)>,
) -> Result<Adapter, String> {
    let adapter = netcoredbg(start.progress)?;
    env.extend(TEST_HOST_ENV.map(|(name, value)| (name.to_string(), value.to_string())));
    (start.progress)(trf!(
        "debugging.adapters.starting_tests",
        command = format!("{program} {}", args.join(" "))
    ));
    let (pid, companion) = companion::start(
        Path::new(program),
        args,
        dir,
        &env,
        start.progress,
        test_host,
        |output| trf!("debugging.adapters.no_test_process", output = output),
    )?;
    Ok(Adapter {
        id: "coreclr",
        program: Some(adapter),
        args: vec!["--interpreter=vscode".into()],
        cwd: dir.to_path_buf(),
        env: super::environment(start.root),
        connection: Connection::Stdio,
        attach: true,
        arguments: attach(&start.title, pid),
        companion: Some(companion),
    })
}

/// The project of a `dotnet run`: its `--project`, else the one of its folder.
pub(super) fn prepare_command(start: Start, plan: Plan) -> Result<Adapter, String> {
    let given = plan.project.as_deref().map(|p| start.dir.join(p));
    let project = match given {
        Some(path) if path.is_dir() => csharp::project_of(&path.join("_"), start.root),
        Some(path) => Some(path),
        None => csharp::project_of(&start.dir.join("_"), start.root),
    }
    .filter(|p| p.is_file())
    .ok_or_else(|| tr!("debugging.adapters.no_dotnet_project").to_string())?;
    prepare(&start, project, &plan.args)
}

fn prepare(start: &Start, project: PathBuf, args: &[String]) -> Result<Adapter, String> {
    let adapter = netcoredbg(start.progress)?;
    build(start, &project)?;
    let assembly = assembly(&project).ok_or_else(|| tr!("debugging.adapters.no_executable"))?;
    Ok(Adapter {
        id: "coreclr",
        program: Some(adapter),
        args: vec!["--interpreter=vscode".into()],
        cwd: start.dir.clone(),
        env: super::environment(start.root),
        connection: Connection::Stdio,
        attach: false,
        arguments: launch(&start.title, &assembly, args, &start.dir, start.env()),
        companion: None,
    })
}

/// `dotnet build` of the project, in Debug. The error has what the compiler said.
fn build(start: &Start, project: &Path) -> Result<(), String> {
    (start.progress)(tr!("debugging.adapters.building_dotnet").into());
    let output = super::hidden("dotnet")
        .args(["build", &text(project), "-c", "Debug", "-nologo"])
        .args(["-v", "q", "-clp:NoSummary"])
        .current_dir(&start.dir)
        .envs(super::environment(start.root))
        .stdin(Stdio::null())
        .output()
        .map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => tr!("debugging.adapters.no_dotnet").to_string(),
            _ => format!("dotnet: {e}"),
        })?;
    if output.status.success() {
        return Ok(());
    }
    let said = String::from_utf8_lossy(&output.stdout);
    Err(trf!(
        "debugging.adapters.build_failed",
        errors = build_errors(&said)
    ))
}

/// The errors of the output of `dotnet build`, else its last lines.
pub fn build_errors(output: &str) -> String {
    let errors: Vec<&str> = (output.lines())
        .map(str::trim)
        .filter(|l| l.contains(": error "))
        .collect();
    let mut unique: Vec<&str> = Vec::new();
    for error in errors {
        if !unique.contains(&error) {
            unique.push(error);
        }
    }
    if !unique.is_empty() {
        return unique.join("\n");
    }
    let lines: Vec<&str> = output.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(12)..].join("\n")
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/csharp_tests.rs"]
mod tests;
