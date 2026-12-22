//! Finding, installing and driving gopls, the language server of Go. It is looked for on the
//! PATH, then where `go install` puts programs (`$GOBIN`, `$GOPATH/bin`, `~/go/bin`); when it
//! is missing and Go is there, `go install golang.org/x/tools/gopls@latest` installs it.

use crate::languages::lsp::{
    Launch,
    provider::{Control, with_control},
};
use serde_json::{Value, json};
use std::{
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

pub fn executable(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

pub fn quiet(program: impl AsRef<std::ffi::OsStr>) -> Command {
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

fn on_path(name: &str) -> Option<PathBuf> {
    let name = executable(name);
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(&name))
        .find(|p| p.is_file())
}

/// The folders where `go install` puts programs, the first one first: `$GOBIN`, the `bin` of
/// each folder of `$GOPATH`, else `~/go/bin`.
pub fn install_dirs(
    gobin: Option<&str>,
    gopath: Option<&str>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(gobin) = gobin.filter(|g| !g.is_empty()) {
        out.push(PathBuf::from(gobin));
    }
    match gopath.filter(|g| !g.is_empty()) {
        Some(gopath) => out.extend(std::env::split_paths(gopath).map(|d| d.join("bin"))),
        None => out.extend(home.map(|h| h.join("go").join("bin"))),
    }
    out
}

/// A Go program (`gopls`, `dlv`): on the PATH, else where `go install` puts it.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    on_path(name).or_else(|| {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from);
        let gobin = std::env::var("GOBIN").ok();
        let gopath = std::env::var("GOPATH").ok();
        install_dirs(gobin.as_deref(), gopath.as_deref(), home.as_deref())
            .into_iter()
            .map(|d| d.join(executable(name)))
            .find(|p| p.is_file())
    })
}

/// The `go` program: on the PATH, else in the usual folder of its installer.
pub fn find_go() -> Option<PathBuf> {
    on_path("go").or_else(|| {
        let usual = if cfg!(windows) {
            PathBuf::from(r"C:\Program Files\Go\bin\go.exe")
        } else {
            PathBuf::from("/usr/local/go/bin/go")
        };
        usual.is_file().then_some(usual)
    })
}

/// What gopls is told: the hints between the words of the code, and the analyses of staticcheck.
pub fn settings() -> Value {
    json!({
        "hints": {
            "assignVariableTypes": true,
            "compositeLiteralFields": true,
            "constantValues": true,
            "functionTypeParameters": true,
            "parameterNames": true,
            "rangeVariableTypes": true,
        },
        "usePlaceholders": false,
        "completeUnimported": true,
        "staticcheck": true,
        "gofumpt": false,
    })
}

pub fn launch(program: PathBuf) -> Launch {
    Launch {
        program,
        args: Vec::new(),
        options: settings(),
        settings: json!({"gopls": settings()}),
    }
}

/// Installs gopls with `go install`, in the background.
pub fn install() {
    let started = control(|c| !std::mem::replace(&mut c.installing, true));
    if !started {
        return;
    }
    thread::spawn(|| {
        let result = match find_go() {
            None => Err(tr!("go.go_not_found").to_string()),
            Some(go) => quiet(go)
                .stdin(Stdio::null())
                .args(["install", "golang.org/x/tools/gopls@latest"])
                .output()
                .map_err(|e| e.to_string())
                .and_then(|output| {
                    if output.status.success() {
                        Ok(())
                    } else {
                        let error = String::from_utf8_lossy(&output.stderr);
                        let last: Vec<&str> = error.lines().rev().take(4).collect();
                        Err(last.into_iter().rev().collect::<Vec<_>>().join(" "))
                    }
                }),
        };
        control(|c| {
            c.installing = false;
            match result {
                Ok(()) => {
                    c.restart_requested = true;
                    c.messages.push((tr!("go.server_installed").into(), false));
                }
                Err(e) => c
                    .messages
                    .push((trf!("go.cannot_install_server", e = e), true)),
            }
        });
    });
}

/// The text through gofmt, without the server.
pub fn gofmt(text: &str) -> Result<String, String> {
    let program = on_path("gofmt")
        .or_else(|| find_go().and_then(|go| Some(go.parent()?.join(executable("gofmt")))))
        .filter(|p| p.is_file())
        .ok_or_else(|| tr!("go.no_gofmt").to_string())?;
    let mut child = quiet(program).spawn().map_err(|e| e.to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let input = text.to_string();
        // Written from another thread: a big file would fill the pipe both ways.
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
            "go.gofmt_failed",
            error = error.lines().next().unwrap_or("").trim()
        ))
    }
}
