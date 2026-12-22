//! Debugging Node.js with js-debug, the debugger of VS Code: its DAP server is a script that
//! Node.js runs and that listens on a port. It debugs a script, or what a package manager
//! starts (`npm run dev`), and TypeScript through its source maps.

use super::{Adapter, Connection, Start, command, install, text};
use crate::{
    features::testing::modules,
    plugins::builtins::runtimes::install::{Kind, program as runtime},
};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

/// What a command of Node.js debugs.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Plan {
    /// The script Node.js runs.
    pub program: Option<String>,
    /// What runs instead of Node.js: a package manager (`npm`, `pnpm`…).
    pub runtime: Option<String>,
    /// The arguments of Node.js, or of the package manager.
    pub runtime_args: Vec<String>,
    /// The arguments of the script.
    pub args: Vec<String>,
}

/// The options of Node.js that take the next word as their value.
const WITH_VALUE: [&str; 10] = [
    "-r",
    "--require",
    "--import",
    "--loader",
    "--experimental-loader",
    "-C",
    "--conditions",
    "--env-file",
    "--run",
    "--watch-path",
];

/// The options of Node.js that run no script.
const NO_SCRIPT: [&str; 10] = [
    "-e",
    "--eval",
    "-p",
    "--print",
    "-i",
    "--interactive",
    "-c",
    "--check",
    "-v",
    "--version",
];

/// What `npm` runs a script of the project with.
const NPM_RUNS: [&str; 7] = ["run", "run-script", "start", "test", "restart", "exec", "x"];

/// The commands of the package managers that run nothing of the project.
const NOT_A_SCRIPT: [&str; 14] = [
    "install",
    "i",
    "ci",
    "add",
    "remove",
    "rm",
    "uninstall",
    "update",
    "upgrade",
    "up",
    "init",
    "publish",
    "link",
    "create",
];

/// Whether a command that starts with the program `name` is one of Node.js.
pub fn is_program(name: &str) -> bool {
    matches!(
        name,
        "node" | "nodejs" | "npm" | "pnpm" | "yarn" | "bun" | "npx" | "tsx" | "ts-node"
    )
}

/// Reads a command of Node.js, cut into words. The error is a message for the user.
pub fn parse(words: &[String]) -> Result<Plan, String> {
    let unsupported = || super::unsupported(words);
    let name = words.first().map(|w| command::name(w)).unwrap_or_default();
    let rest = words.get(1..).unwrap_or_default();
    let first = rest.first().map(String::as_str).unwrap_or_default();
    let script = !first.is_empty() && !first.starts_with('-');
    match name.as_str() {
        "node" | "nodejs" => node(rest, Vec::new()).ok_or_else(unsupported),
        // Node.js itself runs TypeScript with them, which needs no `.cmd` of `node_modules`.
        "tsx" if script && first != "watch" => {
            node(rest, vec!["--import".into(), "tsx".into()]).ok_or_else(unsupported)
        }
        "ts-node" if script => {
            node(rest, vec!["-r".into(), "ts-node/register".into()]).ok_or_else(unsupported)
        }
        "npm" if NPM_RUNS.contains(&first) => Ok(manager(&name, rest)),
        "pnpm" | "yarn" if script && !NOT_A_SCRIPT.contains(&first) => Ok(manager(&name, rest)),
        "bun" if first == "run" && rest.len() > 1 => Ok(manager(&name, rest)),
        "npx" if !rest.is_empty() => Ok(manager(&name, rest)),
        _ => Err(unsupported()),
    }
}

fn manager(name: &str, args: &[String]) -> Plan {
    Plan {
        runtime: Some(name.to_string()),
        runtime_args: args.to_vec(),
        ..Plan::default()
    }
}

/// `[options] script [arguments]`, after options Node.js is already given.
fn node(words: &[String], mut runtime_args: Vec<String>) -> Option<Plan> {
    let mut words = words.iter();
    let mut program = None;
    while let Some(word) = words.next() {
        if word == "--" {
            program = words.next().cloned();
            break;
        } else if NO_SCRIPT.contains(&word.as_str()) {
            return None;
        } else if word.starts_with("--inspect") {
            // The debugger attaches by itself.
        } else if word.starts_with('-') {
            runtime_args.push(word.clone());
            if WITH_VALUE.contains(&word.as_str()) {
                runtime_args.extend(words.next().cloned());
            }
        } else {
            program = Some(word.clone());
            break;
        }
    }
    // `node --test` and `node --run script` have no script.
    let alone = runtime_args.iter().any(|a| a == "--test" || a == "--run");
    (program.is_some() || alone).then(|| Plan {
        program,
        runtime: None,
        runtime_args,
        args: words.cloned().collect(),
    })
}

/// The options that let a Node.js of this version run a TypeScript file: with `tsx` or
/// `ts-node` when the project has one, else by itself when it can. None: it has no way.
pub fn typescript_args(
    tsx: bool,
    ts_node: bool,
    version: (u64, u64),
    extension: &str,
) -> Option<Vec<String>> {
    let words = |words: &[&str]| Some(words.iter().map(|w| w.to_string()).collect());
    let (major, minor) = version;
    if tsx {
        // `--import` takes a loader since Node.js 18.19 and 20.6.
        let import = major > 20 || (major == 20 && minor >= 6) || (major == 18 && minor >= 19);
        return words(&[if import { "--import" } else { "--loader" }, "tsx"]);
    }
    if ts_node {
        return words(&["-r", "ts-node/register"]);
    }
    if extension == "tsx" {
        return None;
    }
    // Node.js removes the types by itself: behind an option at first.
    if major >= 24 || (major == 23 && minor >= 6) || (major == 22 && minor >= 18) {
        words(&[])
    } else if major == 23 || (major == 22 && minor >= 6) {
        words(&["--experimental-strip-types"])
    } else {
        None
    }
}

/// The `launch` request of js-debug. `node` is the Node.js that runs a script.
pub fn launch(title: &str, plan: &Plan, cwd: &Path, root: &Path, node: &Path, env: Value) -> Value {
    let runtime = match &plan.runtime {
        Some(manager) => manager.clone(),
        None => text(node),
    };
    let mut arguments = json!({
        "type": "pwa-node",
        "request": "launch",
        "name": title,
        "cwd": text(cwd),
        "__workspaceFolder": text(root),
        "runtimeExecutable": runtime,
        "runtimeArgs": plan.runtime_args,
        "args": plan.args,
        "env": env,
        // The IDE starts the program (`runInTerminal`), without a terminal: what it writes is
        // read from its streams, and how it ended from its process, which js-debug never
        // tells (no `exited` event). Nothing comes as events, or it would be written twice.
        "console": "integratedTerminal",
        "outputCapture": "std",
        // TypeScript: the breakpoints of a `.ts` are placed through the source maps, those of
        // the compiled files of the project included.
        "sourceMaps": true,
        "resolveSourceMapLocations": ["**", "!**/node_modules/**"],
        "outFiles": [
            format!("{}/**/*.(m|c|)js", text(root).replace('\\', "/")),
            "!**/node_modules/**",
        ],
        "skipFiles": ["<node_internals>/**"],
    });
    if let Some(program) = &plan.program {
        arguments["program"] = json!(text(&modules::normalize(&cwd.join(program))));
    }
    arguments
}

pub(super) fn prepare_file(start: Start, file: &Path) -> Result<Adapter, String> {
    let extension = (file.extension())
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let mut plan = Plan {
        program: Some(text(file)),
        ..Plan::default()
    };
    if matches!(extension.as_str(), "ts" | "mts" | "cts" | "tsx") {
        let node = node_program(start.root)?;
        let has = |module: &str| {
            file.ancestors()
                .skip(1)
                .any(|d| d.join("node_modules").join(module).is_dir())
        };
        plan.runtime_args = typescript_args(has("tsx"), has("ts-node"), version(&node), &extension)
            .ok_or_else(|| tr!("debugging.adapters.no_typescript").to_string())?;
    }
    prepare(&start, plan)
}

pub(super) fn prepare(start: &Start, plan: Plan) -> Result<Adapter, String> {
    let node = node_program(start.root)?;
    let server = install::js_debug(start.progress)?;
    let port = super::free_port()?;
    let host = "127.0.0.1";
    Ok(Adapter {
        id: "pwa-node",
        arguments: launch(
            &start.title,
            &plan,
            &start.dir,
            start.root,
            &node,
            start.env(),
        ),
        program: Some(node),
        args: vec![text(&server), port.to_string(), host.into()],
        cwd: start.dir.clone(),
        env: super::environment(start.root),
        connection: Connection::Tcp {
            host: host.into(),
            port,
        },
        attach: false,
        companion: None,
    })
}

/// The Node.js of the project: the one of its runtimes, else the one of the PATH.
pub(super) fn node_program(root: &Path) -> Result<PathBuf, String> {
    runtime(root, Kind::Node)
        .or_else(|| super::on_path("node"))
        .ok_or_else(|| tr!("debugging.adapters.no_node").to_string())
}

/// The major and minor numbers of the version of a Node.js.
fn version(node: &Path) -> (u64, u64) {
    let output = super::hidden(node)
        .arg("--version")
        .stdin(Stdio::null())
        .output();
    output.map_or((0, 0), |o| {
        parse_version(&String::from_utf8_lossy(&o.stdout))
    })
}

/// `v22.11.0` is (22, 11).
pub fn parse_version(text: &str) -> (u64, u64) {
    let mut numbers = text
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|n| n.parse().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/node_tests.rs"]
mod tests;
