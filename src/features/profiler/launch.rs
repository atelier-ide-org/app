//! Profile: the command of a run configuration run under the sampling profiler of its language,
//! and where the profile is written.

use crate::features::coverage::wrap::{installed, split};
use std::path::{Path, PathBuf};

/// Where the profile of a run goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Output {
    /// A folder where Node.js writes a `.cpuprofile` for each of its processes.
    CpuProfiles(PathBuf),
    /// A speedscope file (py-spy).
    Speedscope(PathBuf),
    /// A profile of the Firefox Profiler, gzipped, that samply saves (with the names of the
    /// native functions next to it, see [`symbols_file`]); `samply load` shows it in the browser.
    Samply(PathBuf),
}

fn quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    if text.contains([' ', '\'', '"', '$', '`']) {
        format!("'{}'", text.replace('\'', "''"))
    } else {
        text.into_owned()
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

/// The command of a run configuration under a profiler, and where its profile goes. Node.js
/// (`node`, and `npm`, `npx`, `pnpm`, `yarn` through `NODE_OPTIONS`), Python (py-spy) and Rust
/// or a native program (samply) are understood.
pub fn command_line(command: &str, root: &Path) -> Result<(String, Output), String> {
    let command = command.trim();
    let words = split(command);
    let Some(program) = words.first() else {
        return Err(tr!("profiler.unsupported_command").into());
    };
    let rest = command.get(program.len()..).unwrap_or("").trim_start();
    let stem = Path::new(program)
        .file_stem()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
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
        _ if stem == "cargo" || is_program(program, root) => {
            if installed("samply").is_none() {
                return Err(tr!("profiler.no_samply").into());
            }
            let file = output(root, "samply.json.gz");
            let _ = std::fs::remove_file(symbols_file(&file));
            let line = format!(
                "samply record --save-only --unstable-presymbolicate -o {} -- {command}",
                quote(&file)
            );
            Ok((line, Output::Samply(file)))
        }
        _ => Err(tr!("profiler.unsupported_command").into()),
    }
}

/// A program of the machine, given by its path (a binary of `target/release`).
fn is_program(program: &str, root: &Path) -> bool {
    let path = root.join(program);
    path.is_file()
        && (cfg!(not(windows))
            || path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("exe")))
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
