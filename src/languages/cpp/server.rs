//! Finding, installing and driving clangd, the language server of C and C++. It is looked for
//! on the PATH (`clangd`, `clangd-19`…), in the folders of the LLVM installers, then in the
//! IDE's own folder, where **C/C++: install the language server** unpacks the release of
//! clangd from GitHub, checked against its SHA-256. clangd reads the compiler flags of the
//! project from `compile_commands.json`: a CMake project without one is told how to make it.

use crate::features::debugging::adapters::install::{self, Archive};
use crate::languages::lsp::{
    Launch,
    provider::{Control, with_control},
};
use serde_json::json;
use std::{
    collections::HashSet,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
};

pub static CONTROL: Mutex<Control> = Mutex::new(Control::new());

fn control<R>(f: impl FnOnce(&mut Control) -> R) -> R {
    with_control(&CONTROL, f)
}

const CLANGD_VERSION: &str = "23.1.0";
/// The archive of clangd for each system, with its SHA-256.
const CLANGD_ASSETS: [(&str, &str, &str); 3] = [
    (
        "windows",
        "windows",
        "23412a240756a162e7b98a282f36aa2a23a88db5ce16a0cbc4fef7253768c810",
    ),
    (
        "linux",
        "linux",
        "e53b1a96196095faedb7642cf64964f7fb9ad4a0c1f00dd2c172a3d9dcbafdfd",
    ),
    (
        "macos",
        "mac",
        "1082e6638223b785ca2daf0939f13afcd0bb95c84ee9a4bbaff4745365159253",
    ),
];

fn executable(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

/// The release of clangd for a system (`std::env::consts::OS` and `ARCH`), when it has one: the
/// releases are built for x86-64 (the one of macOS runs on Apple silicon too).
pub fn archive(os: &str, arch: &str) -> Option<Archive> {
    if os != "macos" && arch != "x86_64" {
        return None;
    }
    let (_, file, sha256) = CLANGD_ASSETS.iter().find(|(o, _, _)| *o == os)?;
    Some(Archive {
        name: "clangd",
        version: CLANGD_VERSION,
        url: format!(
            "https://github.com/clangd/clangd/releases/download/{CLANGD_VERSION}/clangd-{file}-{CLANGD_VERSION}.zip"
        ),
        sha256,
        zip: true,
    })
}

/// Where the IDE keeps the clangd it downloads.
fn managed_base() -> PathBuf {
    crate::cli::data_dir().join("lsp")
}

/// The program in the unpacked release.
fn managed_program(home: &Path) -> PathBuf {
    home.join(format!("clangd_{CLANGD_VERSION}"))
        .join("bin")
        .join(executable("clangd"))
}

/// The folders the installers of LLVM put clangd in.
fn usual_dirs() -> Vec<PathBuf> {
    if cfg!(windows) {
        let mut out = vec![PathBuf::from(r"C:\Program Files\LLVM\bin")];
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            out.push(
                PathBuf::from(local)
                    .join("Programs")
                    .join("LLVM")
                    .join("bin"),
            );
        }
        out
    } else if cfg!(target_os = "macos") {
        vec![
            PathBuf::from("/opt/homebrew/opt/llvm/bin"),
            PathBuf::from("/usr/local/opt/llvm/bin"),
            PathBuf::from("/Library/Developer/CommandLineTools/usr/bin"),
        ]
    } else {
        vec![PathBuf::from("/usr/bin"), PathBuf::from("/usr/local/bin")]
    }
}

/// `clangd`, else the newest `clangd-<version>` of a folder (as Debian names them).
fn in_dir(dir: &Path, name: &str) -> Option<PathBuf> {
    let plain = dir.join(executable(name));
    if plain.is_file() {
        return Some(plain);
    }
    let prefix = format!("{name}-");
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let file = e.file_name().to_string_lossy().into_owned();
            let version: u32 = file.strip_prefix(&prefix)?.parse().ok()?;
            Some((version, e.path()))
        })
        .max_by_key(|(version, _)| *version)
        .map(|(_, path)| path)
}

/// A program of LLVM (`clangd`, `clang-format`): on the PATH, in the folders of the
/// installers, else the one the IDE downloaded.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let path_dirs: Vec<PathBuf> = std::env::var_os("PATH")
        .map(|p| std::env::split_paths(&p).collect())
        .unwrap_or_default();
    path_dirs
        .iter()
        .chain(usual_dirs().iter())
        .find_map(|dir| in_dir(dir, name))
        .or_else(|| {
            let program = managed_program(&managed_base().join("clangd").join(CLANGD_VERSION));
            let wanted = program.with_file_name(executable(name));
            wanted.is_file().then_some(wanted)
        })
}

pub fn launch(program: PathBuf) -> Launch {
    Launch {
        program,
        args: vec![
            "--background-index".into(),
            "--clang-tidy".into(),
            "--header-insertion=iwyu".into(),
            "--completion-style=detailed".into(),
            "--function-arg-placeholders=0".into(),
        ],
        options: json!({"clangdFileStatus": true}),
        settings: serde_json::Value::Null,
    }
}

/// What a project lacks for clangd to know its flags: a CMake project without
/// `compile_commands.json`, at its root or in `build/`. None when nothing is missing.
pub fn missing_compile_commands(root: &Path) -> bool {
    let has = |dir: &Path| dir.join("compile_commands.json").is_file();
    root.join("CMakeLists.txt").is_file() && !has(root) && !has(&root.join("build"))
}

/// Tells once per project and session that `compile_commands.json` is missing.
pub fn hint_compile_commands(root: &Path) {
    static TOLD: Mutex<Option<HashSet<PathBuf>>> = Mutex::new(None);
    if !missing_compile_commands(root) {
        return;
    }
    let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
    if told
        .get_or_insert_with(HashSet::new)
        .insert(root.to_path_buf())
    {
        control(|c| {
            c.messages
                .push((tr!("cpp.no_compile_commands").into(), false))
        });
    }
}

/// The arguments of the cmake that writes `compile_commands.json` in `build/`.
pub fn cmake_args() -> Vec<String> {
    [
        "-S",
        ".",
        "-B",
        "build",
        "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

/// Downloads clangd in the IDE's folder, in the background.
pub fn install() {
    let started = control(|c| !std::mem::replace(&mut c.installing, true));
    if !started {
        return;
    }
    thread::spawn(|| {
        let result = match archive(std::env::consts::OS, std::env::consts::ARCH) {
            None => Err(tr!("cpp.no_release").to_string()),
            Some(archive) => {
                let marker = managed_program(Path::new(""));
                install::ensure(
                    &managed_base(),
                    &archive,
                    &marker,
                    &|_| {},
                    &install::download,
                )
                .map(|home| make_executable(&managed_program(&home)))
            }
        };
        control(|c| {
            c.installing = false;
            match result {
                Ok(()) => {
                    c.restart_requested = true;
                    c.messages.push((tr!("cpp.server_installed").into(), false));
                }
                Err(e) => c
                    .messages
                    .push((trf!("cpp.cannot_install_server", e = e), true)),
            }
        });
    });
}

fn make_executable(program: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = std::fs::metadata(program) {
            let mode = meta.permissions().mode();
            let _ =
                std::fs::set_permissions(program, std::fs::Permissions::from_mode(mode | 0o111));
        }
    }
    #[cfg(not(unix))]
    let _ = program;
}

fn quiet(program: &Path) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The text through clang-format, without the server: it reads the `.clang-format` of the
/// folders above the file.
pub fn clang_format(text: &str, path: Option<&Path>) -> Result<String, String> {
    let program = find_tool("clang-format").ok_or_else(|| tr!("cpp.no_formatter").to_string())?;
    let mut command = quiet(&program);
    let name = path.map_or_else(
        || "stdin.cpp".to_string(),
        |p| p.to_string_lossy().into_owned(),
    );
    command.arg(format!("--assume-filename={name}"));
    if let Some(dir) = path.and_then(Path::parent) {
        command.current_dir(dir);
    }
    let mut child = command.spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = text.to_string();
        thread::spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        });
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if output.status.success() {
        String::from_utf8(output.stdout).map_err(|e| e.to_string())
    } else {
        let error = String::from_utf8_lossy(&output.stderr);
        Err(trf!(
            "cpp.formatter_failed",
            error = error.lines().next().unwrap_or("").trim()
        ))
    }
}
