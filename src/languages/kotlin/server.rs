//! Finding and installing the language server of Kotlin: JetBrains' `kotlin-lsp` or fwcd's
//! `kotlin-language-server` on the PATH, else fwcd's release that the IDE downloads in its own
//! folder (`~/.atelier/lsp/kotlin-language-server`), checked against its SHA-256. Both run on a
//! Java (`JAVA_HOME`, else the PATH); fwcd's formats with ktfmt.

use crate::languages::{
    downloads,
    javascript::server::managed_dir,
    lsp::{
        Launch,
        provider::{Control, with_control},
    },
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    thread,
};

pub static CONTROL: Mutex<Control> = Mutex::new(Control::new());

const VERSION: &str = "1.3.13";
const SHA256: &str = "4fe7d71d087b307c7869036171bd9d8c6a4284cd7c25b89098b0a24eb2d9b6d2";
/// The oldest Java that runs the server.
const MIN_JAVA: u32 = 11;

fn control<R>(f: impl FnOnce(&mut Control) -> R) -> R {
    with_control(&CONTROL, f)
}

fn url() -> String {
    format!("https://github.com/fwcd/kotlin-language-server/releases/download/{VERSION}/server.zip")
}

/// The launcher of the server in its unpacked archive.
pub fn launcher(home: &Path) -> PathBuf {
    let name = if cfg!(windows) {
        "kotlin-language-server.bat"
    } else {
        "kotlin-language-server"
    };
    home.join("server").join("bin").join(name)
}

/// The server the IDE downloaded, when it is there.
fn installed() -> Option<PathBuf> {
    let home = managed_dir().join("kotlin-language-server").join(VERSION);
    Some(launcher(&home)).filter(|p| p.is_file())
}

/// How to start a server for a project: JetBrains' first, then fwcd's.
pub fn launch(_root: &Path) -> Option<Launch> {
    if let Some(program) = downloads::on_path(&["kotlin-lsp"]) {
        return Some(Launch {
            program,
            args: vec!["--stdio".into()],
            options: json!({}),
            settings: serde_json::Value::Null,
        });
    }
    let program = downloads::on_path(&["kotlin-language-server"]).or_else(installed)?;
    Some(Launch {
        program,
        args: Vec::new(),
        options: json!({
            "storagePath": managed_dir().join("kotlin-storage").to_string_lossy(),
        }),
        settings: json!({"kotlin": {}}),
    })
}

/// Downloads fwcd's server in the IDE's folder, in the background.
pub fn install() {
    let started = control(|c| !std::mem::replace(&mut c.installing, true));
    if !started {
        return;
    }
    thread::spawn(|| {
        let result = match crate::languages::java::server::java() {
            Some((_, version)) if version >= MIN_JAVA => {
                let archive = downloads::archive("kotlin-language-server", VERSION, url(), SHA256);
                downloads::ensure(&archive, &launcher(Path::new(""))).map(|_| ())
            }
            Some((_, version)) => Err(trf!(
                "kotlin.java_too_old",
                version = version,
                min = MIN_JAVA
            )),
            None => Err(trf!("kotlin.java_missing", min = MIN_JAVA)),
        };
        control(|c| {
            c.installing = false;
            match result {
                Ok(()) => {
                    c.restart_requested = true;
                    c.messages
                        .push((tr!("kotlin.server_installed").into(), false));
                }
                Err(e) => c
                    .messages
                    .push((trf!("kotlin.cannot_install_server", e = e), true)),
            }
        });
    });
}
