//! Run with Coverage for C and C++ built by CMake: the project is built again in a folder of its
//! own, `build-coverage`, with the flags of the coverage of clang (`-fprofile-instr-generate
//! -fcoverage-mapping`, then `llvm-profdata` and `llvm-cov export` write LCOV) or of gcc
//! (`--coverage`, then gcovr writes Cobertura), and the program or its tests (`ctest`) run from
//! there.

use super::{Spec, parse::Format, wrap};
use std::path::{Component, Path, PathBuf};

/// The folder the project is built in with coverage, next to its `CMakeLists.txt`.
pub const BUILD_DIR: &str = "build-coverage";

/// The tools found on the machine.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    /// clang, with `llvm-profdata` and `llvm-cov`.
    pub clang: bool,
    pub gcovr: bool,
    pub ninja: bool,
}

impl Tools {
    pub fn find() -> Tools {
        let has = |name: &str| wrap::installed(name).is_some();
        Tools {
            clang: has("clang") && has("llvm-profdata") && has("llvm-cov"),
            gcovr: has("gcovr"),
            ninja: has("ninja"),
        }
    }
}

/// What runs with coverage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// `ctest`, with its arguments but its `--test-dir`.
    Ctest(Vec<String>),
    /// A program of the build folder, by its path in it (without the folder of a configuration,
    /// `Debug`), and its arguments.
    Program(PathBuf, Vec<String>),
}

/// The top folder of the CMake project of `dir`, up to the root.
pub fn cmake_project(dir: &Path, root: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .take_while(|d| d.starts_with(root))
        .filter(|d| d.join("CMakeLists.txt").is_file())
        .last()
        .map(Path::to_path_buf)
}

/// A folder named as the ones CMake builds in (`build`, `cmake-build-debug`, `out`).
fn is_build_dir(dir: &Path) -> bool {
    let name = dir
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    name.starts_with("build") || name.starts_with("cmake-build") || name == "out"
}

/// What a command of a CMake project runs: `ctest`, or a program of a build folder of the
/// project (its last command, after the build: `cmake --build build && ./build/app`).
pub fn target(command: &str, dir: &Path, project: &Path) -> Option<Target> {
    let (_, last) = wrap::last_command(command);
    let (_, _, last) = wrap::unwrap_line(last);
    let words = wrap::split(&last);
    let (program, args) = words.split_first()?;
    let stem = Path::new(program)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if stem == "ctest" {
        let mut rest = Vec::new();
        let mut skip = false;
        for arg in args {
            match arg.as_str() {
                _ if skip => skip = false,
                "--test-dir" => skip = true,
                a if a.starts_with("--test-dir=") => {}
                _ => rest.push(arg.clone()),
            }
        }
        return Some(Target::Ctest(rest));
    }
    if !program.contains(['/', '\\']) {
        return None;
    }
    let path = normalize(&dir.join(program));
    // The folder with the cache of CMake nearest the program, else the outermost one named as
    // a build folder.
    let above: Vec<&Path> = path
        .ancestors()
        .skip(1)
        .take_while(|d| d.starts_with(project) && *d != project)
        .collect();
    let build = match above.iter().find(|d| d.join("CMakeCache.txt").is_file()) {
        Some(build) => *build,
        None => *above.iter().rev().find(|d| is_build_dir(d))?,
    };
    let mut rel = PathBuf::new();
    for part in path.strip_prefix(build).ok()?.components() {
        let name = part.as_os_str().to_string_lossy();
        if !matches!(
            name.as_ref(),
            "Debug" | "Release" | "RelWithDebInfo" | "MinSizeRel"
        ) {
            rel.push(part);
        }
    }
    if cfg!(windows) && rel.extension().is_none() {
        rel.set_extension("exe");
    }
    Some(Target::Program(rel, args.to_vec()))
}

/// A path without its `.` and `..`.
fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            part => out.push(part),
        }
    }
    out
}

/// The files of the run, as the command names them.
pub struct Files {
    /// The folder of the `.profraw` of clang.
    pub raw: String,
    /// The merged profile of clang.
    pub profdata: String,
    /// The report: LCOV (clang) or Cobertura (gcovr).
    pub report: String,
}

/// The command that builds the project in `build-coverage`, runs the target there and writes the
/// report. None without the tools.
pub fn line(
    target: &Target,
    project: &Path,
    tools: Tools,
    files: &Files,
    windows: bool,
) -> Option<String> {
    let q = |p: &Path| wrap::quote(&p.to_string_lossy());
    let build = project.join(BUILD_DIR);
    let (flags, link, compilers) = if tools.clang {
        (
            "-fprofile-instr-generate -fcoverage-mapping",
            "-fprofile-instr-generate",
            "-DCMAKE_C_COMPILER=clang -DCMAKE_CXX_COMPILER=clang++",
        )
    } else if tools.gcovr {
        (
            "--coverage",
            "--coverage",
            "-DCMAKE_C_COMPILER=gcc -DCMAKE_CXX_COMPILER=g++",
        )
    } else {
        return None;
    };
    // Ninja builds with one configuration, in the folder itself.
    let generator = if tools.ninja { " -G Ninja" } else { "" };
    let configure = format!(
        "cmake -S {} -B {}{generator} -DCMAKE_BUILD_TYPE=Debug {compilers} \
         '-DCMAKE_C_FLAGS={flags}' '-DCMAKE_CXX_FLAGS={flags}' \
         '-DCMAKE_EXE_LINKER_FLAGS={link}' '-DCMAKE_SHARED_LINKER_FLAGS={link}'",
        q(project),
        q(&build)
    );
    let compile = format!("cmake --build {}", q(&build));
    let args = |args: &[String]| {
        args.iter()
            .map(|a| format!(" {}", wrap::quote(a)))
            .collect::<String>()
    };
    let (run, objects) = match target {
        Target::Ctest(rest) => {
            let run = format!("ctest --test-dir {}{}", q(&build), args(rest));
            let objects = if windows {
                format!(
                    "(Get-ChildItem -LiteralPath {} -Recurse -Filter *.exe | Where-Object FullName -notmatch 'CMakeFiles' | ForEach-Object {{ '-object'; $_.FullName }})",
                    q(&build)
                )
            } else {
                format!(
                    "$(find {} -type f -perm -u+x ! -path '*/CMakeFiles/*' -exec printf -- '-object %s ' {{}} +)",
                    q(&build)
                )
            };
            (run, objects)
        }
        Target::Program(rel, rest) => {
            let program = q(&build.join(rel));
            let call = if windows { "& " } else { "" };
            (
                format!("{call}{program}{}", args(rest)),
                format!("-object {program}"),
            )
        }
    };
    let raw = wrap::quote(&files.raw);
    let profdata = wrap::quote(&files.profdata);
    let report = wrap::quote(&files.report);
    let line = if tools.clang {
        let pattern = wrap::literal(&format!(
            "{}{}%p.profraw",
            files.raw,
            if windows { '\\' } else { '/' }
        ));
        let export = format!("llvm-cov export -format=lcov -instr-profile={profdata} {objects}");
        if windows {
            format!(
                "{configure}; {compile}; $env:LLVM_PROFILE_FILE={pattern}; {run}; \
                 Remove-Item Env:LLVM_PROFILE_FILE; llvm-profdata merge -sparse -o {profdata} \
                 (Get-ChildItem -LiteralPath {raw} -Filter *.profraw).FullName; \
                 {export} | Out-File -Encoding utf8 {report}"
            )
        } else {
            format!(
                "{configure} && {compile} && LLVM_PROFILE_FILE={pattern} {run}; \
                 llvm-profdata merge -sparse -o {profdata} {raw}/*.profraw; {export} > {report}"
            )
        }
    } else {
        // `-d`: the counters are deleted once read, the next run starts from zero.
        let gcovr = format!(
            "gcovr -r {} -d --cobertura {report} {}",
            q(project),
            q(&build)
        );
        let then = if windows { ";" } else { " &&" };
        format!("{configure}{then} {compile}{then} {run}; {gcovr}")
    };
    Some(line)
}

/// The command of a run configuration of C or C++ with coverage, when it runs `ctest` or a
/// program of the build folder of a CMake project; an error without the tools.
pub fn command_line(
    command: &str,
    dir: &Path,
    root: &Path,
) -> Option<Result<(String, Spec), String>> {
    let project = cmake_project(dir, root)?;
    let target = target(command, dir, &project)?;
    let tools = Tools::find();
    let (raw, raw_read) = run_file(root, "profraw");
    let _ = std::fs::create_dir_all(&raw_read);
    let (profdata, _) = run_file(root, "profdata");
    let (format, extension) = match tools.clang {
        true => (Format::Lcov, "info"),
        false => (Format::Cobertura, "cobertura.xml"),
    };
    let (report, read) = run_file(root, extension);
    let files = Files {
        raw,
        profdata,
        report,
    };
    let Some(line) = line(&target, &project, tools, &files, cfg!(windows)) else {
        return Some(Err(tr!("coverage.no_native_tools").into()));
    };
    let base = match format {
        Format::Lcov => dir.to_path_buf(),
        _ => project.clone(),
    };
    let spec = Spec {
        reports: vec![read],
        format,
        base,
        hint: tr!("coverage.no_native_tools").into(),
    };
    Some(Ok((line, spec)))
}

/// A file of the runs with coverage of the project, emptied first.
fn run_file(root: &Path, extension: &str) -> (String, PathBuf) {
    use std::hash::BuildHasher;
    let hash = foldhash::fast::FixedState::with_seed(0).hash_one(root);
    let read = std::env::temp_dir().join(format!("atelier-coverage-{hash:x}.{extension}"));
    let _ = std::fs::remove_file(&read);
    let _ = std::fs::remove_dir_all(&read);
    (read.to_string_lossy().into_owned(), read)
}

#[cfg(test)]
#[path = "../../../test/features/coverage/native_tests.rs"]
mod tests;
