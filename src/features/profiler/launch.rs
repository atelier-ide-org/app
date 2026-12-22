//! Profile: the command of a run configuration run under the sampling profiler of its language,
//! and where the profile is written.

use crate::features::coverage::wrap::{
    first_word, go_parts, installed, last_command, split, unwrap_line,
};
use std::path::{Path, PathBuf};

/// Where the profile of a run goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    /// A folder where Node.js writes a `.cpuprofile` for each of its processes.
    CpuProfiles(PathBuf),
    /// A speedscope file (py-spy, dotnet-trace).
    Speedscope(PathBuf),
    /// A profile of the Firefox Profiler, gzipped, that samply saves (with the names of the
    /// native functions next to it, see [`symbols_file`]); `samply load` shows it in the browser.
    Samply(PathBuf),
    /// Another file the Profiler reads: the text of `go tool pprof -raw`, the samples of Java
    /// Flight Recorder printed by `jfr print --json`.
    File(PathBuf),
}

fn quote(path: &Path) -> String {
    quote_word(&path.to_string_lossy())
}

fn quote_word(text: &str) -> String {
    if text.contains([' ', '\'', '"', '$', '`', ',', ';', '&']) {
        format!("'{}'", text.replace('\'', "''"))
    } else {
        text.to_string()
    }
}

/// The folder of the profiles of a project, the same for each run (so is the command, and the
/// temporary configuration made for it), emptied first.
fn output(root: &Path, name: &str) -> PathBuf {
    use std::hash::BuildHasher;
    let hash = foldhash::fast::FixedState::with_seed(0).hash_one(root);
    let path = std::env::temp_dir().join(format!("atelier-profile-{hash:x}-{name}"));
    let _ = std::fs::remove_dir_all(&path);
    let _ = std::fs::remove_file(&path);
    path
}

/// The command of a run configuration under a profiler, and where its profile goes. `dir` is the
/// folder it runs in. Node.js (`node`, and `npm`, `npx`, `pnpm`, `yarn` through
/// `NODE_OPTIONS`), Python (py-spy), Go (`go test -cpuprofile`, `go run` through samply), .NET
/// (`dotnet run` through dotnet-trace), the JVM (`java` with Java Flight Recorder) and Rust or a
/// native program, C and C++ included (samply), are understood. Of a line of several commands
/// (`cmake --build build && ./build/app`), the last one is profiled.
pub fn command_line(command: &str, dir: &Path, root: &Path) -> Result<(String, Output), String> {
    let (prefix, folder, command) = unwrap_line(command);
    let dir = folder.map_or_else(|| dir.to_path_buf(), |f| dir.join(f));
    let (before, last) = last_command(&command);
    let (_, _, last) = unwrap_line(last);
    let (line, output) = profiled(&last, &dir, root)?;
    Ok((format!("{prefix}{before}{line}"), output))
}

fn profiled(command: &str, dir: &Path, root: &Path) -> Result<(String, Output), String> {
    let command = command.trim();
    let words = split(command);
    let (program, rest) = first_word(command);
    if words.is_empty() {
        return Err(tr!("profiler.unsupported_command").into());
    }
    let program = &program;
    let stem = Path::new(program)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let sub = words.get(1).map(String::as_str);
    match stem.as_str() {
        "node" => {
            let dir = output(root, "cpuprofile");
            let line = format!("{program} --cpu-prof --cpu-prof-dir={} {rest}", quote(&dir));
            Ok((line, Output::CpuProfiles(dir)))
        }
        "npm" | "npx" | "pnpm" | "yarn" => {
            let dir = output(root, "cpuprofile");
            let options = format!("--cpu-prof --cpu-prof-dir={}", dir.to_string_lossy());
            let line = if cfg!(windows) {
                format!(
                    "$env:NODE_OPTIONS='{}'; {command}; Remove-Item Env:NODE_OPTIONS",
                    options.replace('\'', "''")
                )
            } else {
                format!("NODE_OPTIONS='{options}' {command}")
            };
            Ok((line, Output::CpuProfiles(dir)))
        }
        "python" | "python3" | "py" | "pytest" => {
            if installed("py-spy").is_none() {
                return Err(tr!("profiler.no_py_spy").into());
            }
            let file = output(root, "speedscope.json");
            let line = format!(
                "py-spy record --format speedscope -o {} -- {command}",
                quote(&file)
            );
            Ok((line, Output::Speedscope(file)))
        }
        "go" if sub == Some("test") => {
            let profile = output(root, "go.pprof");
            let binary = output(
                root,
                if cfg!(windows) {
                    "go.test.exe"
                } else {
                    "go.test"
                },
            );
            let text = output(root, "pprof.txt");
            let line = go_test(&words[2..], &profile, &binary, &text);
            Ok((line, Output::File(text)))
        }
        "go" if sub == Some("run") => {
            samply()?;
            let binary = output(root, if cfg!(windows) { "go.exe" } else { "go.bin" });
            let file = samply_file(root);
            let (flags, packages, args) = go_parts(&words[2..]);
            let build: Vec<String> = flags
                .iter()
                .chain(&packages)
                .map(|w| quote_word(w))
                .collect();
            let args: String = args.iter().map(|a| format!(" {}", quote_word(a))).collect();
            let then = if cfg!(windows) { ";" } else { " &&" };
            let line = format!(
                "go build -o {} {}{then} {}",
                quote(&binary),
                build.join(" "),
                samply_record(&file, &format!("{}{args}", quote(&binary)))
            );
            Ok((line, Output::Samply(file)))
        }
        "dotnet" if sub == Some("run") => {
            if crate::wsl::parse(root).is_none() && installed("dotnet-trace").is_none() {
                return Err(tr!("profiler.no_dotnet_trace").into());
            }
            let program = dotnet_program(&words[2..], dir)
                .ok_or_else(|| tr!("profiler.no_dotnet_program").to_string())?;
            let trace = output(root, "dotnet.nettrace");
            let file = trace.with_extension("speedscope.json");
            let _ = std::fs::remove_file(&file);
            Ok((dotnet_trace(&program, &trace), Output::Speedscope(file)))
        }
        "gradle" | "gradlew" => Err(tr!("profiler.no_gradle_run").into()),
        "java" => {
            let jfr = jfr_program().ok_or_else(|| tr!("profiler.no_jfr").to_string())?;
            let recording = output(root, "recording.jfr");
            let json = output(root, "jfr.json");
            let line = java_flight(program, rest, &recording, &json, &jfr, cfg!(windows));
            Ok((line, Output::File(json)))
        }
        _ if stem == "cargo" || is_program(program, dir) || is_program(program, root) => {
            samply()?;
            let file = samply_file(root);
            Ok((samply_record(&file, command), Output::Samply(file)))
        }
        _ => Err(tr!("profiler.unsupported_command").into()),
    }
}

/// samply, which profiles native programs: an error that says how to install it.
fn samply() -> Result<(), String> {
    match installed("samply") {
        Some(_) => Ok(()),
        None => Err(tr!("profiler.no_samply").into()),
    }
}

/// The profile samply saves, and the names of its functions next to it, removed first.
fn samply_file(root: &Path) -> PathBuf {
    let file = output(root, "samply.json.gz");
    let _ = std::fs::remove_file(symbols_file(&file));
    file
}

fn samply_record(file: &Path, command: &str) -> String {
    format!(
        "samply record --save-only --unstable-presymbolicate -o {} -- {command}",
        quote(file)
    )
}

/// `go test` with its CPU profile, then the profile written as text by `go tool pprof -raw`.
/// The test program is kept in the temporary folder, not in the package.
pub fn go_test(words: &[String], profile: &Path, binary: &Path, text: &Path) -> String {
    let args: String = words
        .iter()
        .map(|w| format!(" {}", quote_word(w)))
        .collect();
    format!(
        "go test -cpuprofile {} -o {}{args}; go tool pprof -raw -output {} {} {}",
        quote(profile),
        quote(binary),
        quote(text),
        quote(binary),
        quote(profile)
    )
}

/// The program `dotnet run` runs: the project (`--project`, else the one of the folder), its
/// configuration (`-c`, `Debug`), its target framework (`-f`, else the first of the project)
/// and the arguments after `--`. The library is `bin/<configuration>/<framework>/<name>.dll`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DotnetProgram {
    pub project: PathBuf,
    pub configuration: String,
    pub framework: String,
    pub library: PathBuf,
    pub args: Vec<String>,
}

pub fn dotnet_program(words: &[String], dir: &Path) -> Option<DotnetProgram> {
    let mut project: Option<PathBuf> = None;
    let mut configuration = "Debug".to_string();
    let mut framework: Option<String> = None;
    let mut args = Vec::new();
    let mut i = 0;
    while let Some(word) = words.get(i) {
        let value = words.get(i + 1).cloned();
        match word.as_str() {
            "--" => {
                args = words[i + 1..].to_vec();
                break;
            }
            "--project" | "-p" => project = value.map(|v| dir.join(v)),
            "--configuration" | "-c" => configuration = value.unwrap_or(configuration),
            "--framework" | "-f" => framework = value,
            _ => {
                i += 1;
                continue;
            }
        }
        i += 2;
    }
    let project = match project {
        Some(p) if p.is_dir() => csproj_in(&p)?,
        Some(p) => p,
        None => csproj_in(dir)?,
    };
    let text = std::fs::read_to_string(&project).unwrap_or_default();
    let tag = |name: &str| {
        let open = format!("<{name}>");
        let start = text.find(&open)? + open.len();
        let end = text[start..].find('<')? + start;
        Some(text[start..end].trim().to_string())
    };
    let framework = framework.or_else(|| tag("TargetFramework")).or_else(|| {
        tag("TargetFrameworks")?
            .split(';')
            .next()
            .map(str::to_string)
    })?;
    let name = tag("AssemblyName").unwrap_or_else(|| {
        project
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    });
    let library = project
        .parent()?
        .join("bin")
        .join(&configuration)
        .join(&framework)
        .join(format!("{name}.dll"));
    Some(DotnetProgram {
        project,
        configuration,
        framework,
        library,
        args,
    })
}

fn csproj_in(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "csproj"))
}

/// The program built, then run by dotnet-trace, which writes a speedscope file next to its trace
/// (`dotnet run` would trace the build, not the program it starts).
pub fn dotnet_trace(program: &DotnetProgram, trace: &Path) -> String {
    let args: String = (program.args.iter())
        .map(|a| format!(" {}", quote_word(a)))
        .collect();
    format!(
        "dotnet build {} -c {} -f {}; dotnet-trace collect --format speedscope -o {} -- dotnet {}{args}",
        quote(&program.project),
        quote_word(&program.configuration),
        quote_word(&program.framework),
        quote(trace),
        quote(&program.library)
    )
}

/// `jfr`, which prints a recording of Java Flight Recorder: on the PATH, else in the JDK of
/// `JAVA_HOME`.
fn jfr_program() -> Option<PathBuf> {
    installed("jfr").or_else(|| {
        let home = PathBuf::from(std::env::var_os("JAVA_HOME")?);
        let name = if cfg!(windows) { "jfr.exe" } else { "jfr" };
        Some(home.join("bin").join(name)).filter(|p| p.is_file())
    })
}

/// `java` recording with Java Flight Recorder, then its samples printed as JSON.
pub fn java_flight(
    java: &str,
    rest: &str,
    recording: &Path,
    json: &Path,
    jfr: &Path,
    windows: bool,
) -> String {
    // Quoted: PowerShell would take the comma for a list.
    let option = format!(
        "'-XX:StartFlightRecording=filename={},settings=profile'",
        recording.to_string_lossy().replace('\'', "''")
    );
    let call = if windows { "& " } else { "" };
    let print = format!(
        "{call}{} print --events jdk.ExecutionSample --json {}",
        quote(jfr),
        quote(recording)
    );
    let write = if windows {
        format!("{print} | Out-File -Encoding utf8 {}", quote(json))
    } else {
        format!("{print} > {}", quote(json))
    };
    format!("{} {option} {rest}; {write}", quote_word(java))
}

/// A program of the machine, given by its path from `dir` (a binary of `target/release`, of
/// the build folder of CMake). On Windows, `build/app` is `build/app.exe`.
fn is_program(program: &str, dir: &Path) -> bool {
    let path = dir.join(program);
    if cfg!(windows) {
        let exe =
            |p: &Path| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe"));
        exe(&path) || path.extension().is_none() && exe(&path.with_extension("exe"))
    } else {
        path.is_file()
    }
}

/// The names of the native functions samply writes next to a profile with
/// `--unstable-presymbolicate`: `profile.json.gz` has `profile.json.syms.json`.
pub fn symbols_file(profile: &Path) -> PathBuf {
    profile.with_extension("syms.json")
}

/// `samply load`, which serves a saved profile to the Firefox Profiler in the browser.
pub fn browser_command(profile: &Path) -> String {
    format!("samply load {}", quote(profile))
}

/// The profile Node.js wrote that holds the most: `npm` runs several processes of Node.js,
/// each writes its own, the program is the one that worked.
pub fn largest_profile(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "cpuprofile"))
        .max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}

#[cfg(test)]
#[path = "../../../test/features/profiler/launch_tests.rs"]
mod tests;
