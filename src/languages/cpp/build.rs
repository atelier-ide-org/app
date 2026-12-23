//! Building a C or C++ program to run or debug it, as CLion does: with the build of the project
//! when it has one, else the file alone.
//!
//! - a CMake project is configured in `build/` (in Debug, with `compile_commands.json` for
//!   clangd) and built with `cmake --build build`; the program is the executable target whose
//!   sources hold the file, as the CMake File API tells it;
//! - a folder with a `Makefile` is built with `make`, and its program is the default goal when it
//!   is a single obvious one;
//! - a Meson project is built with `meson compile -C builddir`, its program read from the
//!   introspection of the build;
//! - else the file is compiled alone, with debug information, by the first compiler found:
//!   clang, gcc, else MSVC (`cl`, through `vswhere` and `vcvars64.bat` on Windows), into a folder
//!   of the temporary directory.

use serde_json::Value;
use std::{
    hash::{Hash, Hasher},
    path::{Path, PathBuf},
    sync::OnceLock,
};

/// What builds the program of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum System {
    /// `source` has the top `CMakeLists.txt`; the build goes in `source/build`.
    CMake {
        source: PathBuf,
        build: PathBuf,
    },
    Make {
        dir: PathBuf,
    },
    /// `source` has the top `meson.build`; the build goes in `source/builddir`.
    Meson {
        source: PathBuf,
        build: PathBuf,
    },
    /// The file alone.
    Single,
}

/// A program the build runs, in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub program: String,
    pub args: Vec<String>,
    pub dir: PathBuf,
}

/// How to build and run the program of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Build {
    pub system: System,
    /// Each once the one before went well.
    pub steps: Vec<Step>,
    /// Where the program may be, the likeliest first; empty when the build does not tell it.
    pub program: Vec<PathBuf>,
    /// The folder the program runs in.
    pub cwd: PathBuf,
}

/// The family of a compiler, which says how it is given the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Clang,
    Gcc,
    Msvc,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Compiler {
    pub family: Family,
    pub program: PathBuf,
    /// The `vcvars64.bat` that makes the environment of MSVC, when `cl` is not on the PATH.
    pub vcvars: Option<PathBuf>,
}

const CPP: &[&str] = &["cpp", "cc", "cxx", "c++", "hpp", "hh", "hxx"];

/// Whether a file is C++ rather than C.
pub fn is_cpp(file: &Path) -> bool {
    file.extension()
        .is_some_and(|e| CPP.contains(&e.to_string_lossy().to_lowercase().as_str()))
}

/// The folders from the one of `file` up to the root of the project.
fn up<'a>(file: &'a Path, root: &'a Path) -> impl Iterator<Item = &'a Path> {
    file.ancestors()
        .skip(1)
        .take_while(move |d| d.starts_with(root))
}

fn has(dir: &Path, names: &[&str]) -> bool {
    names.iter().any(|n| dir.join(n).is_file())
}

const MAKEFILES: &[&str] = &["GNUmakefile", "makefile", "Makefile"];

/// What builds `file`: the top CMake project around it, else the nearest `Makefile`, else the top
/// Meson project, else nothing.
pub fn system_of(file: &Path, root: &Path) -> System {
    if let Some(source) = up(file, root)
        .filter(|d| has(d, &["CMakeLists.txt"]))
        .last()
    {
        return System::CMake {
            source: source.to_path_buf(),
            build: source.join("build"),
        };
    }
    if let Some(dir) = up(file, root).find(|d| has(d, MAKEFILES)) {
        return System::Make {
            dir: dir.to_path_buf(),
        };
    }
    if let Some(source) = up(file, root).filter(|d| has(d, &["meson.build"])).last() {
        return System::Meson {
            source: source.to_path_buf(),
            build: source.join("builddir"),
        };
    }
    System::Single
}

fn exe(name: &str, windows: bool) -> String {
    if windows && !name.ends_with(".exe") {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

// ---- Compilers ---------------------------------------------------------------------------

/// The first compiler of the folders (the PATH): clang, then gcc, then `cl`; else MSVC through
/// its `vcvars64.bat` when Visual Studio has one.
pub fn find_compiler(
    cpp: bool,
    dirs: &[PathBuf],
    windows: bool,
    vcvars: Option<PathBuf>,
) -> Option<Compiler> {
    let names = [
        (Family::Clang, if cpp { "clang++" } else { "clang" }),
        (Family::Gcc, if cpp { "g++" } else { "gcc" }),
        (Family::Msvc, "cl"),
    ];
    for (family, name) in names {
        if family == Family::Msvc && !windows {
            continue;
        }
        let file = exe(name, windows);
        if let Some(program) = dirs.iter().map(|d| d.join(&file)).find(|p| p.is_file()) {
            return Some(Compiler {
                family,
                program,
                vcvars: None,
            });
        }
    }
    vcvars.map(|vcvars| Compiler {
        family: Family::Msvc,
        program: PathBuf::from("cl"),
        vcvars: Some(vcvars),
    })
}

/// The `vcvars64.bat` of an installation of Visual Studio.
pub fn vcvars_of(installation: &Path) -> PathBuf {
    installation
        .join("VC")
        .join("Auxiliary")
        .join("Build")
        .join("vcvars64.bat")
}

/// The `vcvars64.bat` of the newest Visual Studio with the C++ tools, as `vswhere` finds it.
/// Asked once.
fn vcvars() -> Option<PathBuf> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            if !cfg!(windows) {
                return None;
            }
            let base = std::env::var_os("ProgramFiles(x86)")?;
            let vswhere = Path::new(&base)
                .join("Microsoft Visual Studio")
                .join("Installer")
                .join("vswhere.exe");
            let output = quiet(&vswhere)
                .args(["-latest", "-products", "*", "-requires"])
                .arg("Microsoft.VisualStudio.Component.VC.Tools.x86.x64")
                .args(["-property", "installationPath"])
                .output()
                .ok()?;
            let installation = String::from_utf8_lossy(&output.stdout).trim().to_string();
            let file = vcvars_of(Path::new(&installation));
            (!installation.is_empty() && file.is_file()).then_some(file)
        })
        .clone()
}

/// The folders of the PATH.
pub fn path_dirs() -> Vec<PathBuf> {
    std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default()
}

/// The compiler of this machine for a file of C (`cpp` false) or C++.
pub fn compiler(cpp: bool) -> Option<Compiler> {
    let dirs = path_dirs();
    find_compiler(cpp, &dirs, cfg!(windows), None).or_else(|| {
        let vcvars = vcvars()?;
        find_compiler(cpp, &[], true, Some(vcvars))
    })
}

/// A program without the console window Windows would open for it.
pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut command = std::process::Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// Where the program of a file built alone goes: a folder of the temporary directory of its
/// own, named after the file.
pub fn output_of(file: &Path, temp: &Path, windows: bool) -> PathBuf {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    file.hash(&mut hasher);
    temp.join("atelier-cpp")
        .join(format!("{stem}-{:08x}", hasher.finish() as u32))
        .join(exe(&stem, windows))
}

/// The arguments that compile `file` alone into `output`, with debug information and without
/// optimization; MSVC gives the column of its errors.
pub fn compile_args(compiler: &Compiler, file: &Path, output: &Path) -> Vec<String> {
    let file = file.to_string_lossy().into_owned();
    let out = output.to_string_lossy().into_owned();
    match compiler.family {
        Family::Clang | Family::Gcc => {
            vec![file, "-g".into(), "-O0".into(), "-o".into(), out]
        }
        Family::Msvc => {
            let dir = output.parent().unwrap_or(Path::new("."));
            let dir = format!("{}\\", dir.to_string_lossy());
            vec![
                "/nologo".into(),
                "/EHsc".into(),
                "/Zi".into(),
                "/Od".into(),
                "/diagnostics:column".into(),
                format!("/Fe{out}"),
                format!("/Fo{dir}"),
                format!("/Fd{dir}"),
                file,
            ]
        }
    }
}

/// A word of a batch file.
fn bat_quote(word: &str) -> String {
    if word.is_empty() || word.contains([' ', '&', '(', ')', '^', '|', '<', '>']) {
        format!("\"{word}\"")
    } else {
        word.to_string()
    }
}

/// The batch file that compiles with MSVC in the environment `vcvars64.bat` makes.
pub fn msvc_script(vcvars: &Path, args: &[String]) -> String {
    let args: Vec<String> = args.iter().map(|a| bat_quote(a)).collect();
    format!(
        "@echo off\r\ncall {} >nul || exit /b 1\r\ncl {} || exit /b 1\r\n",
        bat_quote(&vcvars.to_string_lossy()),
        args.join(" ")
    )
}

// ---- CMake -------------------------------------------------------------------------------

/// Asks CMake to describe its targets at the next configure (the File API).
pub fn query_targets(build: &Path) {
    let query = build.join(".cmake").join("api").join("v1").join("query");
    if std::fs::create_dir_all(&query).is_ok() {
        let _ = std::fs::write(query.join("codemodel-v2"), b"");
    }
}

/// The folder of the answers of the File API.
fn reply_dir(build: &Path) -> PathBuf {
    build.join(".cmake").join("api").join("v1").join("reply")
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// A path of a reply: relative to `base`, or whole.
fn joined(base: &Path, path: &str) -> PathBuf {
    let path = Path::new(path);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Two paths of the disk compared: the same separators, whatever the case on Windows.
fn same(a: &Path, b: &Path) -> bool {
    let text = |p: &Path| {
        let p = crate::project::simplify(p)
            .to_string_lossy()
            .replace('\\', "/");
        if cfg!(windows) { p.to_lowercase() } else { p }
    };
    text(a) == text(b)
}

/// The program of a target of the File API (`target-*.json`) when it is an executable whose
/// sources hold `file`. `source` and `build` are the top folders of the project.
pub fn target_program(target: &Value, source: &Path, build: &Path, file: &Path) -> Option<PathBuf> {
    if target["type"].as_str() != Some("EXECUTABLE") {
        return None;
    }
    let holds = (target["sources"].as_array()?.iter())
        .filter_map(|s| s["path"].as_str())
        .any(|p| same(&joined(source, p), file));
    if !holds {
        return None;
    }
    let artifact = target["artifacts"].as_array()?.first()?["path"].as_str()?;
    Some(joined(build, artifact))
}

/// The executable of the CMake build whose sources hold `file`, from the last answer of the
/// File API; the Debug configuration when there are several.
pub fn cmake_program(source: &Path, build: &Path, file: &Path) -> Option<PathBuf> {
    let reply = reply_dir(build);
    let mut indexes: Vec<PathBuf> = std::fs::read_dir(&reply)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("index-") && name.ends_with(".json")
        })
        .collect();
    indexes.sort();
    let index = read_json(indexes.last()?)?;
    let model = index["reply"]["codemodel-v2"]["jsonFile"].as_str()?;
    let model = read_json(&reply.join(model))?;
    let configurations = model["configurations"].as_array()?;
    let configuration = (configurations.iter())
        .find(|c| c["name"].as_str() == Some("Debug"))
        .or_else(|| configurations.first())?;
    (configuration["targets"].as_array()?.iter())
        .filter_map(|t| t["jsonFile"].as_str())
        .filter_map(|json| read_json(&reply.join(json)))
        .find_map(|target| target_program(&target, source, build, file))
}

/// The calls of a function in a CMake or Meson file (`add_executable(app main.cpp)`), each as
/// its words, without the comments and the quotes.
fn calls(text: &str, function: &str) -> Vec<Vec<String>> {
    let text: String = text
        .lines()
        .map(|l| l.split('#').next().unwrap_or(""))
        .collect::<Vec<_>>()
        .join("\n");
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(at) = rest.find(function) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + function.len()..].trim_start();
        rest = &rest[at + function.len()..];
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some(inside) = after.strip_prefix('(') else {
            continue;
        };
        let end = inside.find(')').unwrap_or(inside.len());
        let words = inside[..end]
            .split(|c: char| c.is_whitespace() || c == ',')
            .map(|w| w.trim_matches(['"', '\'']))
            .filter(|w| !w.is_empty())
            .map(str::to_string)
            .collect();
        out.push(words);
    }
    out
}

/// The keywords of `add_executable` that are not sources.
const CMAKE_KEYWORDS: &[&str] = &["WIN32", "MACOSX_BUNDLE", "EXCLUDE_FROM_ALL", "IMPORTED"];

/// The executable a build file declares for `file`: the one that names it among its sources,
/// else the only one. `function` is `add_executable` or `executable`.
pub fn declared_executable(text: &str, function: &str, file: &Path) -> Option<String> {
    let name = file.file_name()?.to_string_lossy().into_owned();
    let all: Vec<Vec<String>> = calls(text, function)
        .into_iter()
        .filter(|words| words.len() > 1 && !words.iter().any(|w| w == "ALIAS"))
        .collect();
    let names = |words: &Vec<String>| {
        words[1..].iter().any(|w| {
            !CMAKE_KEYWORDS.contains(&w.as_str())
                && Path::new(w)
                    .file_name()
                    .is_some_and(|n| n.to_string_lossy() == name)
        })
    };
    if let Some(words) = all.iter().find(|w| names(w)) {
        return Some(words[0].clone());
    }
    match all.as_slice() {
        [only] => Some(only[0].clone()),
        _ => None,
    }
}

/// Where an executable target may be, when CMake did not say it yet: in the folder of its
/// `CMakeLists.txt` in the build, or under the `Debug` folder of the generators of Visual Studio.
pub fn cmake_candidates(source: &Path, build: &Path, file: &Path, windows: bool) -> Vec<PathBuf> {
    for dir in file
        .ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(source))
    {
        let Ok(text) = std::fs::read_to_string(dir.join("CMakeLists.txt")) else {
            continue;
        };
        if let Some(name) = declared_executable(&text, "add_executable", file) {
            let relative = dir.strip_prefix(source).unwrap_or(Path::new(""));
            let name = exe(&name, windows);
            let here = build.join(relative);
            return vec![
                here.join(&name),
                here.join("Debug").join(&name),
                build.join(&name),
                build.join("Debug").join(&name),
                build.join("bin").join(&name),
            ];
        }
    }
    Vec::new()
}

/// Whether a CMake project runs tests with CTest: `enable_testing()` or `include(CTest)` in one
/// of its `CMakeLists.txt` around `file`.
pub fn enables_testing(source: &Path, file: &Path) -> bool {
    file.ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(source))
        .filter_map(|d| std::fs::read_to_string(d.join("CMakeLists.txt")).ok())
        .any(|text| {
            let text = text.to_lowercase();
            text.contains("enable_testing(") || text.contains("include(ctest)")
        })
}

/// The steps that configure (when not done yet, or without the File API answer) and build a
/// CMake project, in Debug.
pub fn cmake_steps(source: &Path, build: &Path) -> Vec<Step> {
    let configured = build.join("CMakeCache.txt").is_file() && reply_dir(build).is_dir();
    let relative = build
        .strip_prefix(source)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|_| build.to_string_lossy().into_owned());
    let mut steps = Vec::new();
    if !configured {
        let mut args = super::server::cmake_args();
        if let Some(at) = args.iter().position(|a| a == "build") {
            args[at] = relative.clone();
        }
        args.push("-DCMAKE_BUILD_TYPE=Debug".into());
        steps.push(Step {
            program: "cmake".into(),
            args,
            dir: source.to_path_buf(),
        });
    }
    steps.push(Step {
        program: "cmake".into(),
        args: vec![
            "--build".into(),
            relative,
            "--config".into(),
            "Debug".into(),
        ],
        dir: source.to_path_buf(),
    });
    steps
}

// ---- Meson -------------------------------------------------------------------------------

/// The executable of the introspection of Meson (`meson-info/intro-targets.json`) whose sources
/// hold `file`.
pub fn meson_program(targets: &Value, file: &Path) -> Option<PathBuf> {
    targets.as_array()?.iter().find_map(|target| {
        if target["type"].as_str() != Some("executable") {
            return None;
        }
        let holds = (target["target_sources"].as_array()?.iter())
            .filter_map(|s| s["sources"].as_array())
            .flatten()
            .filter_map(Value::as_str)
            .any(|s| same(Path::new(s), file));
        if !holds {
            return None;
        }
        Some(PathBuf::from(
            target["filename"].as_array()?.first()?.as_str()?,
        ))
    })
}

/// Where the program of `file` is in a Meson build: as its introspection says, else the
/// executable its `meson.build` declares, in the same folder of the build.
pub fn meson_candidates(source: &Path, build: &Path, file: &Path, windows: bool) -> Vec<PathBuf> {
    let intro = build.join("meson-info").join("intro-targets.json");
    if let Some(found) = read_json(&intro).and_then(|t| meson_program(&t, file)) {
        return vec![found];
    }
    for dir in file
        .ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(source))
    {
        let Ok(text) = std::fs::read_to_string(dir.join("meson.build")) else {
            continue;
        };
        if let Some(name) = declared_executable(&text, "executable", file) {
            let relative = dir.strip_prefix(source).unwrap_or(Path::new(""));
            let here = build.join(relative);
            return vec![here.join(exe(&name, windows)), here.join(&name)];
        }
    }
    Vec::new()
}

// ---- Make --------------------------------------------------------------------------------

/// The program a `Makefile` makes by default, when it is a single obvious one: its
/// `.DEFAULT_GOAL`, else its first target, or the only prerequisite of a first `all`.
pub fn default_goal(makefile: &str) -> Option<String> {
    let plain = |t: &str| !t.is_empty() && !t.starts_with('.') && !t.contains(['%', '$', '/']);
    let mut first: Option<(String, Vec<String>)> = None;
    for line in makefile.lines() {
        if line.starts_with('\t') {
            continue;
        }
        let line = line.split('#').next().unwrap_or("").trim();
        if let Some(goal) = line.strip_prefix(".DEFAULT_GOAL") {
            let goal = goal.trim_start_matches([' ', ':', '?', '=']).trim();
            return plain(goal).then(|| goal.to_string());
        }
        let Some(colon) = line.find(':') else {
            continue;
        };
        // An assignment: `CC := gcc`, `FLAGS = -a:b`.
        if line[colon + 1..].starts_with('=') || line[..colon].contains('=') {
            continue;
        }
        if first.is_none() {
            let targets: Vec<&str> = line[..colon].split_whitespace().collect();
            if let [target] = targets.as_slice()
                && plain(target)
            {
                let prerequisites = line[colon + 1..]
                    .trim_start_matches(':')
                    .split('|')
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .map(str::to_string)
                    .collect();
                first = Some((target.to_string(), prerequisites));
            }
        }
    }
    let (target, prerequisites) = first?;
    if matches!(target.as_str(), "all" | "default") {
        return match prerequisites.as_slice() {
            [only] if plain(only) => Some(only.clone()),
            _ => None,
        };
    }
    let object = Path::new(&target).extension().is_some_and(|e| {
        matches!(
            e.to_string_lossy().as_ref(),
            "o" | "obj" | "a" | "so" | "lib"
        )
    });
    (!object).then_some(target)
}

/// `make`, or the `mingw32-make` of MinGW on Windows.
pub fn make_program(dirs: &[PathBuf], windows: bool) -> String {
    let found = |name: &str| dirs.iter().any(|d| d.join(exe(name, windows)).is_file());
    if windows && !found("make") && found("mingw32-make") {
        "mingw32-make".into()
    } else {
        "make".into()
    }
}

// ---- The build of a file -----------------------------------------------------------------

/// How to build and run the program of `file`. `compiler` finds the compiler of a file built
/// alone; `temp` is where it goes. Writes the files the build needs (the query of the File API,
/// the batch file of MSVC). The error is a message for the user.
pub fn plan_with(
    file: &Path,
    root: &Path,
    compiler: &dyn Fn(bool) -> Option<Compiler>,
    temp: &Path,
    windows: bool,
) -> Result<Build, String> {
    let dir = file.parent().unwrap_or(root).to_path_buf();
    match system_of(file, root) {
        System::CMake { source, build } => {
            query_targets(&build);
            let program = match cmake_program(&source, &build, file) {
                Some(found) => vec![found],
                None => cmake_candidates(&source, &build, file, windows),
            };
            Ok(Build {
                steps: cmake_steps(&source, &build),
                program,
                cwd: source.clone(),
                system: System::CMake { source, build },
            })
        }
        System::Make { dir } => {
            let text = MAKEFILES
                .iter()
                .find_map(|n| std::fs::read_to_string(dir.join(n)).ok())
                .unwrap_or_default();
            let program = match default_goal(&text) {
                Some(goal) if windows => vec![dir.join(exe(&goal, true)), dir.join(&goal)],
                Some(goal) => vec![dir.join(goal)],
                None => Vec::new(),
            };
            Ok(Build {
                steps: vec![Step {
                    program: make_program(&path_dirs(), windows),
                    args: Vec::new(),
                    dir: dir.clone(),
                }],
                program,
                cwd: dir.clone(),
                system: System::Make { dir },
            })
        }
        System::Meson { source, build } => {
            let mut steps = Vec::new();
            if !build.join("meson-private").is_dir() {
                steps.push(Step {
                    program: "meson".into(),
                    args: vec![
                        "setup".into(),
                        "builddir".into(),
                        "--buildtype=debug".into(),
                    ],
                    dir: source.clone(),
                });
            }
            steps.push(Step {
                program: "meson".into(),
                args: vec!["compile".into(), "-C".into(), "builddir".into()],
                dir: source.clone(),
            });
            Ok(Build {
                steps,
                program: meson_candidates(&source, &build, file, windows),
                cwd: source.clone(),
                system: System::Meson { source, build },
            })
        }
        System::Single => {
            let compiler =
                compiler(is_cpp(file)).ok_or_else(|| tr!("cpp.no_compiler").to_string())?;
            let output = output_of(file, temp, windows);
            if let Some(parent) = output.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let args = compile_args(&compiler, file, &output);
            let step = match &compiler.vcvars {
                Some(vcvars) => {
                    let script = output.with_file_name("build.bat");
                    std::fs::write(&script, msvc_script(vcvars, &args))
                        .map_err(|e| e.to_string())?;
                    Step {
                        program: script.to_string_lossy().into_owned(),
                        args: Vec::new(),
                        dir: dir.clone(),
                    }
                }
                None => Step {
                    program: compiler.program.to_string_lossy().into_owned(),
                    args,
                    dir: dir.clone(),
                },
            };
            Ok(Build {
                system: System::Single,
                steps: vec![step],
                program: vec![output],
                cwd: dir,
            })
        }
    }
}

/// [`plan_with`] on this machine.
pub fn plan(file: &Path, root: &Path) -> Result<Build, String> {
    plan_with(file, root, &compiler, &std::env::temp_dir(), cfg!(windows))
}

/// Where the program is once built: the File API answers after the first configure.
pub fn locate(build: &Build, file: &Path) -> Option<PathBuf> {
    let windows = cfg!(windows);
    let found = match &build.system {
        System::CMake { source, build } => cmake_program(source, build, file)
            .map(|p| vec![p])
            .unwrap_or_else(|| cmake_candidates(source, build, file, windows)),
        System::Meson { source, build } => meson_candidates(source, build, file, windows),
        _ => build.program.clone(),
    };
    found.into_iter().find(|p| p.is_file())
}

fn quote(word: &str, windows: bool) -> String {
    if windows {
        format!("'{}'", word.replace('\'', "''"))
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

/// The line the run console types: the steps, each once the one before went well, then the
/// program, the first of its places that exists.
pub fn run_line(build: &Build, root: &Path, windows: bool) -> String {
    let mut parts: Vec<String> = (build.steps.iter())
        .map(|s| crate::plugins::command_in(&s.dir, root, &s.program, &s.args))
        .collect();
    let missing = tr!("cpp.no_program");
    match build.program.as_slice() {
        [] => {}
        [only] if matches!(build.system, System::Single) => parts.push(crate::plugins::line_in(
            &build.cwd,
            root,
            crate::plugins::shell_command(&only.to_string_lossy(), &[]),
        )),
        places => {
            let places: Vec<String> = (places.iter())
                .map(|p| quote(&p.to_string_lossy(), windows))
                .collect();
            let run = if windows {
                format!(
                    "$exe = @({}) | Where-Object {{ Test-Path -LiteralPath $_ }} | Select-Object -First 1; if ($exe) {{ & $exe }} else {{ Write-Error {}; exit 1 }}",
                    places.join(", "),
                    quote(missing, true)
                )
            } else {
                format!(
                    "{{ for exe in {}; do if [ -x \"$exe\" ]; then \"$exe\"; exit $?; fi; done; echo {} >&2; exit 1; }}",
                    places.join(" "),
                    quote(missing, false)
                )
            };
            parts.push(crate::plugins::line_in(&build.cwd, root, run));
        }
    }
    chain(&parts, windows)
}

/// Commands run one after the other while they go well.
pub fn chain(parts: &[String], windows: bool) -> String {
    if !windows {
        return parts.join(" && ");
    }
    let mut out = String::new();
    for (index, part) in parts.iter().rev().enumerate() {
        out = if index == 0 {
            part.clone()
        } else {
            format!("{part}; if ($?) {{ {out} }}")
        };
    }
    out
}

#[cfg(test)]
#[path = "../../../test/languages/cpp/build_tests.rs"]
mod tests;
