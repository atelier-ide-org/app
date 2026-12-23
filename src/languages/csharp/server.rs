//! Finding and installing the language server of C#: `csharp-ls` (a .NET tool) on the PATH or
//! in `~/.dotnet/tools`, else OmniSharp on the PATH. The IDE installs `csharp-ls` with
//! `dotnet tool install -g csharp-ls` when .NET is there. It reads the solution (`.sln`) or the
//! project (`.csproj`) of the folder it is started in.

use crate::languages::{
    downloads,
    lsp::{
        Launch,
        provider::{Control, with_control},
    },
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
};

pub static CONTROL: Mutex<Control> = Mutex::new(Control::new());

fn control<R>(f: impl FnOnce(&mut Control) -> R) -> R {
    with_control(&CONTROL, f)
}

/// The folder of the global .NET tools.
fn tools_dir() -> Option<PathBuf> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    Some(PathBuf::from(home).join(".dotnet").join("tools"))
}

/// `csharp-ls`: on the PATH, else where `dotnet tool install -g` puts it.
pub fn find_csharp_ls() -> Option<PathBuf> {
    downloads::on_path(&["csharp-ls"]).or_else(|| {
        let dir = tools_dir()?;
        let name = if cfg!(windows) {
            "csharp-ls.exe"
        } else {
            "csharp-ls"
        };
        Some(dir.join(name)).filter(|p| p.is_file())
    })
}

/// The solution the server should read: the only `.sln` of the root, when there is one.
pub fn solution(root: &Path) -> Option<PathBuf> {
    let mut found: Vec<PathBuf> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("sln") || e.eq_ignore_ascii_case("slnx"))
        })
        .collect();
    found.sort();
    (found.len() == 1).then(|| found.remove(0))
}

pub fn launch(root: &Path) -> Option<Launch> {
    if let Some(program) = find_csharp_ls() {
        let mut args = Vec::new();
        if let Some(sln) = solution(root) {
            args.push("--solution".into());
            args.push(sln.to_string_lossy().into_owned());
        }
        return Some(Launch {
            program,
            args,
            options: json!({}),
            settings: json!({"csharp": {}}),
        });
    }
    let program = downloads::on_path(&["OmniSharp", "omnisharp"])?;
    Some(Launch {
        program,
        args: vec!["-lsp".into()],
        options: json!({}),
        settings: serde_json::Value::Null,
    })
}

fn quiet(program: &str) -> Command {
    let mut command = Command::new(program);
    command
        .stdin(Stdio::null())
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

/// Installs `csharp-ls` as a global .NET tool, in the background.
pub fn install() {
    let started = control(|c| !std::mem::replace(&mut c.installing, true));
    if !started {
        return;
    }
    thread::spawn(|| {
        let result = quiet("dotnet")
            .args(["tool", "install", "--global", "csharp-ls"])
            .output()
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    tr!("csharp.dotnet_not_found").to_string()
                } else {
                    e.to_string()
                }
            })
            .and_then(|output| {
                let said = String::from_utf8_lossy(&output.stdout).into_owned()
                    + &String::from_utf8_lossy(&output.stderr);
                // Installed already: the tool is there.
                if output.status.success() || said.contains("already installed") {
                    Ok(())
                } else {
                    let last: Vec<&str> = said.lines().rev().take(4).collect();
                    Err(last.into_iter().rev().collect::<Vec<_>>().join(" "))
                }
            });
        control(|c| {
            c.installing = false;
            match result {
                Ok(()) => {
                    c.restart_requested = true;
                    c.messages
                        .push((tr!("csharp.server_installed").into(), false));
                }
                Err(e) => c
                    .messages
                    .push((trf!("csharp.cannot_install_server", e = e), true)),
            }
        });
    });
}
