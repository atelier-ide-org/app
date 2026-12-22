//! Debugging Java: java-debug, a bundle of jdtls, which starts a debug adapter inside the
//! language server and gives its port.
//!
//! What is debugged is the active file when it has a `main`, or a run configuration that names
//! a Java program (`config`). jdtls, which knows the project as its build does, says where the
//! class is, builds it and gives its class path; the `launch` request is made from that
//! (`launch`).

mod config;
mod launch;

use super::{Adapter, Connection, Target};
use crate::languages::{
    java::{Step, Unavailable, debug_server},
    lsp::{Client, path_to_uri},
};
use config::{Main, Request};
use launch::MainClass;
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, SystemTime},
};

/// How long jdtls may take to answer about a project it may still be reading.
const ANSWER: Duration = Duration::from_secs(600);
const BUILD: Duration = Duration::from_secs(1800);

fn is_java(file: &Path) -> bool {
    (file.extension()).is_some_and(|e| e.eq_ignore_ascii_case("java"))
}

/// Whether a Java source declares a `main` method, the old form or the newer ones
/// (`void main()`, in a class or alone in the file).
fn has_main(text: &str) -> bool {
    let mut rest = text;
    while let Some(at) = rest.find("void") {
        let before = rest[..at].chars().next_back();
        let after = &rest[at + 4..];
        rest = after;
        let name = after.trim_start();
        let apart = name.len() < after.len();
        let word_start = before.is_none_or(|c| !(c.is_alphanumeric() || c == '_'));
        if apart
            && word_start
            && let Some(call) = name.strip_prefix("main")
            && call.trim_start().starts_with('(')
        {
            return true;
        }
    }
    false
}

/// What `target` asks to debug: its configuration, else its file. None when it is not a Java
/// program.
fn request(target: &Target) -> Option<Request> {
    match (&target.config, &target.file) {
        (Some(config), _) => config::parse(config, &target.root),
        (None, Some(file)) if is_java(file) => Some(Request {
            main: Main::File(file.clone()),
            cwd: target.root.clone(),
            args: Vec::new(),
            vm_args: Vec::new(),
            class_paths: Vec::new(),
        }),
        _ => None,
    }
}

/// Whether a file declares a `main`. The last answer is kept while the file does not change:
/// the interface asks at each frame.
fn file_has_main(file: &Path) -> bool {
    static LAST: Mutex<Option<(PathBuf, Option<SystemTime>, bool)>> = Mutex::new(None);
    let modified = std::fs::metadata(file).and_then(|m| m.modified()).ok();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    match &*last {
        Some((path, at, found)) if path == file && *at == modified => *found,
        _ => {
            let found = std::fs::read_to_string(file).is_ok_and(|text| has_main(&text));
            *last = Some((file.to_path_buf(), modified, found));
            found
        }
    }
}

/// Whether `target` is a Java program this module can debug, told at once.
pub fn supports(target: &Target) -> bool {
    match request(target) {
        Some(Request {
            main: Main::File(file),
            ..
        }) if target.config.is_none() => file_has_main(&file),
        found => found.is_some(),
    }
}

fn unavailable(reason: Unavailable) -> String {
    match reason {
        Unavailable::Missing => tr!("debugging.java.needs_server").into(),
        Unavailable::Install(e) => trf!("debugging.java.cannot_install", e = e),
        Unavailable::Start(e) => trf!("debugging.java.server_failed", e = e),
    }
}

/// Runs a command of jdtls or of java-debug.
fn execute(
    client: &Client,
    command: &str,
    arguments: Value,
    timeout: Duration,
) -> Result<Value, String> {
    client
        .execute_blocking(command, arguments, timeout)
        .map_err(|e| {
            // jdtls knows the commands of the bundles it loaded, and no other.
            if e.contains("No delegateCommandHandler") {
                tr!("debugging.java.bundle_not_loaded").into()
            } else {
                trf!("debugging.java.server_error", e = e)
            }
        })
}

/// The class to start: jdtls looks in the file, or in the whole project.
fn main_class(client: &Client, target: &Target, request: &Request) -> Result<MainClass, String> {
    let in_file = match &request.main {
        Main::File(file) => {
            let uri = json!([path_to_uri(file)]);
            execute(client, "vscode.java.resolveMainMethod", uri, ANSWER)
                .map(|answer| launch::main_classes(&answer))
                .unwrap_or_default()
        }
        _ => Vec::new(),
    };
    let found = if in_file.is_empty() {
        let answer = execute(client, "vscode.java.resolveMainClass", json!([]), ANSWER)?;
        launch::main_classes(&answer)
    } else {
        in_file
    };
    // The caret chooses between the classes of the active file only.
    let line = target.line.filter(|_| target.config.is_none());
    match (launch::pick(&found, request, line), &request.main) {
        (Ok(main), _) => Ok(main),
        // A class jdtls does not know, on the class path the command gives.
        (Err(_), Main::Class(class)) if !request.class_paths.is_empty() => Ok(MainClass {
            class: class.clone(),
            project: String::new(),
            file: None,
            line: None,
        }),
        (Err(e), _) => Err(e),
    }
}

fn adapter(
    client: &Client,
    target: &Target,
    request: Request,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    progress(tr!("debugging.java.looking_for_main").into());
    let main = main_class(client, target, &request)?;
    let known = [json!(main.class), json!(main.project)];
    let (modules, classes) = if main.project.is_empty() && !request.class_paths.is_empty() {
        let given = request.class_paths.iter();
        let given = given.map(|p| p.to_string_lossy().into_owned());
        (Vec::new(), given.collect())
    } else {
        progress(tr!("debugging.java.building").into());
        let params = json!({
            "mainClass": main.class,
            "projectName": main.project,
            "isFullBuild": false,
        });
        let status = execute(
            client,
            "vscode.java.buildWorkspace",
            json!([params.to_string()]),
            BUILD,
        )?;
        if !launch::built(&status) {
            return Err(tr!("debugging.java.compile_errors").into());
        }
        let answer = execute(client, "vscode.java.resolveClasspath", json!(known), ANSWER)?;
        launch::class_paths(&answer)
            .ok_or_else(|| trf!("debugging.java.no_class_path", class = main.class))?
    };
    let java = execute(
        client,
        "vscode.java.resolveJavaExecutable",
        json!(known),
        ANSWER,
    )
    .ok();
    let java = java.as_ref().and_then(Value::as_str);
    let mut arguments = launch::arguments(&main, &request, &modules, &classes, java);
    if cfg!(windows) {
        let length = execute(
            client,
            "vscode.java.inferLaunchCommandLength",
            json!([arguments.to_string()]),
            ANSWER,
        );
        if let Some(length) = length.ok().and_then(|l| l.as_u64()) {
            launch::shortened(&mut arguments, length);
        }
    }
    progress(tr!("debugging.java.starting_adapter").into());
    let answer = execute(client, "vscode.java.startDebugSession", json!([]), ANSWER)?;
    let port = launch::port(&answer).ok_or_else(|| tr!("debugging.java.no_port").to_string())?;
    Ok(Adapter {
        id: "java",
        program: None,
        args: Vec::new(),
        cwd: request.cwd,
        env: Vec::new(),
        connection: Connection::Tcp {
            host: "127.0.0.1".into(),
            port,
        },
        attach: false,
        arguments,
        companion: None,
    })
}

/// See [`super::prepare`].
pub fn prepare(target: &Target, progress: &dyn Fn(String)) -> Result<Adapter, String> {
    let request =
        request(target).ok_or_else(|| tr!("debugging.java.unsupported_target").to_string())?;
    prepare_request(target, request, progress)
}

/// A class built elsewhere (from Kotlin), started from its class path, in `cwd`.
pub fn prepare_class(
    target: &Target,
    class: String,
    class_paths: Vec<PathBuf>,
    cwd: PathBuf,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    let request = Request {
        main: Main::Class(class),
        cwd,
        args: Vec::new(),
        vm_args: Vec::new(),
        class_paths,
    };
    prepare_request(target, request, progress)
}

/// jdtls with java-debug, started the first time.
fn server(
    root: &Path,
    progress: &dyn Fn(String),
) -> Result<crate::languages::java::DebugServer, String> {
    debug_server(root, &|step| {
        progress(
            match step {
                Step::Installing => tr!("debugging.java.installing"),
                Step::Starting => tr!("debugging.java.starting_server"),
                Step::Restarting => tr!("debugging.java.restarting_server"),
            }
            .into(),
        )
    })
    .map_err(unavailable)
}

/// A JVM of this machine that waits for a debugger on `port` (the tests of a build started
/// with its debug option): java-debug attaches to it. `cwd` is the folder of its module.
pub fn prepare_attach(
    target: &Target,
    port: u16,
    cwd: PathBuf,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    let server = server(&target.root, progress)?;
    progress(tr!("debugging.java.starting_adapter").into());
    let answer = execute(
        &server.client,
        "vscode.java.startDebugSession",
        json!([]),
        ANSWER,
    )?;
    let listen = launch::port(&answer).ok_or_else(|| tr!("debugging.java.no_port").to_string())?;
    let title = super::title(target);
    Ok(Adapter {
        id: "java",
        program: None,
        args: Vec::new(),
        cwd,
        env: Vec::new(),
        connection: Connection::Tcp {
            host: "127.0.0.1".into(),
            port: listen,
        },
        attach: true,
        arguments: launch::attach_arguments(&title, port),
        companion: None,
    })
}

fn prepare_request(
    target: &Target,
    request: Request,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    let server = server(&target.root, progress)?;
    // jdtls reads a folder without a build file from the documents it is shown, and the
    // editor has shown none to a server started here.
    let shown = match &request.main {
        Main::File(file) if server.own => std::fs::read_to_string(file).ok().map(|text| {
            let uri = path_to_uri(file);
            server.client.notify(
                "textDocument/didOpen",
                json!({"textDocument": {"uri": uri, "languageId": "java", "version": 0, "text": text}}),
            );
            uri
        }),
        _ => None,
    };
    let result = adapter(&server.client, target, request, progress);
    if let Some(uri) = shown {
        server.client.notify(
            "textDocument/didClose",
            json!({"textDocument": {"uri": uri}}),
        );
    }
    result
}

#[cfg(test)]
#[path = "../../../../../test/features/debugging/adapters/java/mod.rs"]
mod tests;
