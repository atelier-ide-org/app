//! What jdtls and java-debug answer, read, and the `launch` request made from it.

use super::config::{Main, Request};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A class with a `main`, as `vscode.java.resolveMainClass` and `vscode.java.resolveMainMethod`
/// give it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MainClass {
    /// Its full name; `module/name` in a project with modules.
    pub class: String,
    /// The project of jdtls it belongs to; empty when jdtls names none.
    pub project: String,
    pub file: Option<PathBuf>,
    /// The 0-based line of its `main`, when the answer tells it.
    pub line: Option<usize>,
}

/// The classes of an answer of jdtls.
pub fn main_classes(answer: &Value) -> Vec<MainClass> {
    let Some(items) = answer.as_array() else {
        return Vec::new();
    };
    items
        .iter()
        .filter_map(|item| {
            Some(MainClass {
                class: item["mainClass"].as_str()?.to_string(),
                project: item["projectName"].as_str().unwrap_or_default().to_string(),
                file: item["filePath"].as_str().map(PathBuf::from),
                line: (item["range"]["start"]["line"].as_u64()).map(|l| l as usize),
            })
        })
        .collect()
}

/// A path as two places of the disk are compared: without the `\\?\` of Windows, and whatever
/// the case there.
fn comparable(path: &Path) -> String {
    let text = crate::project::simplify(path)
        .to_string_lossy()
        .replace('\\', "/");
    if cfg!(windows) {
        text.to_lowercase()
    } else {
        text
    }
}

fn inside(file: &Path, dir: &Path) -> bool {
    let dir = comparable(dir);
    let dir = dir.trim_end_matches('/');
    comparable(file)
        .strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// The name of a class without its module.
fn bare(class: &str) -> &str {
    class.rsplit('/').next().unwrap_or(class)
}

/// The class a request starts, among the ones jdtls found. `line` is the 0-based line of the
/// caret in the file, which chooses between the classes of one file.
pub fn pick(
    found: &[MainClass],
    request: &Request,
    line: Option<usize>,
) -> Result<MainClass, String> {
    match &request.main {
        Main::File(file) => {
            let here = comparable(file);
            let of_file: Vec<&MainClass> = found
                .iter()
                .filter(|m| m.file.as_deref().is_none_or(|f| comparable(f) == here))
                .collect();
            let before_caret = line.and_then(|line| {
                of_file
                    .iter()
                    .filter(|m| m.line.is_some_and(|l| l <= line))
                    .max_by_key(|m| m.line)
            });
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            let named = of_file.iter().find(|m| {
                let class = bare(&m.class);
                class.rsplit('.').next() == Some(&*stem)
            });
            before_caret
                .or(named)
                .or(of_file.first())
                .map(|m| (*m).clone())
                .ok_or_else(|| {
                    let name = file.file_name().unwrap_or_default().to_string_lossy();
                    trf!("debugging.java.no_main_in_file", file = name)
                })
        }
        Main::Class(class) => {
            let named: Vec<&MainClass> = found
                .iter()
                .filter(|m| m.class == *class || bare(&m.class) == bare(class))
                .collect();
            let near = named
                .iter()
                .find(|m| m.file.as_deref().is_some_and(|f| inside(f, &request.cwd)));
            near.or(named.first())
                .map(|m| (*m).clone())
                .ok_or_else(|| trf!("debugging.java.class_not_found", class = class))
        }
        Main::Only => {
            let near: Vec<&MainClass> = found
                .iter()
                .filter(|m| m.file.as_deref().is_some_and(|f| inside(f, &request.cwd)))
                .collect();
            let among = if near.is_empty() {
                found.iter().collect()
            } else {
                near
            };
            match among.as_slice() {
                [] => Err(tr!("debugging.java.no_main_class").into()),
                [only] => Ok((*only).clone()),
                several => {
                    let mut names: Vec<&str> = several.iter().map(|m| bare(&m.class)).collect();
                    names.sort_unstable();
                    names.dedup();
                    Err(trf!(
                        "debugging.java.several_main_classes",
                        classes = names.join(", ")
                    ))
                }
            }
        }
    }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|i| i.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The module paths and the class paths of `vscode.java.resolveClasspath`; None when the answer
/// holds neither.
pub fn class_paths(answer: &Value) -> Option<(Vec<String>, Vec<String>)> {
    let modules = strings(&answer[0]);
    let classes = strings(&answer[1]);
    (!modules.is_empty() || !classes.is_empty()).then_some((modules, classes))
}

/// The port of the adapter `vscode.java.startDebugSession` started.
pub fn port(answer: &Value) -> Option<u16> {
    let number = answer.as_u64().or_else(|| answer["port"].as_u64())?;
    u16::try_from(number).ok().filter(|p| *p != 0)
}

/// Whether `vscode.java.buildWorkspace` built the project without an error.
pub fn built(answer: &Value) -> bool {
    // 0 failed, 1 succeeded, 2 with errors, 3 cancelled.
    answer.as_u64() == Some(1)
}

/// A word as java-debug reads it back from a line: as the C runtime does on Windows, as a shell
/// does elsewhere.
fn quoted(word: &str, windows: bool) -> String {
    let special: &[char] = if windows {
        &[' ', '\t', '"']
    } else {
        &[' ', '\t', '"', '\'', '\\']
    };
    if !word.is_empty() && !word.contains(special) {
        return word.to_string();
    }
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in word.chars() {
        match c {
            '\\' if windows => slashes += 1,
            '\\' => out.push_str("\\\\"),
            '"' => {
                // On Windows the backslashes before a quote are doubled, and the others not.
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            other => {
                out.push_str(&"\\".repeat(slashes));
                out.push(other);
                slashes = 0;
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// Words as the one line java-debug splits again.
pub fn command_line(words: &[String], windows: bool) -> String {
    let words: Vec<String> = words.iter().map(|w| quoted(w, windows)).collect();
    words.join(" ")
}

/// How java-debug shortens a command line Windows refuses for its length: a jar that holds the
/// class path, or with modules, which a jar cannot name, a file of arguments.
pub fn shortened(arguments: &mut Value, length: u64) {
    // What vscode-java-debug takes as the longest command line of Windows.
    const LONGEST: u64 = 8092;
    if length < LONGEST {
        return;
    }
    let modules = arguments["modulePaths"]
        .as_array()
        .is_some_and(|m| !m.is_empty());
    arguments["shortenCommandLine"] = json!(if modules { "argfile" } else { "jarmanifest" });
}

/// The arguments of the `launch` request of java-debug.
pub fn arguments(
    main: &MainClass,
    request: &Request,
    modules: &[String],
    classes: &[String],
    java: Option<&str>,
) -> Value {
    let mut arguments = json!({
        "type": "java",
        "name": bare(&main.class),
        "request": "launch",
        "mainClass": main.class,
        "projectName": main.project,
        "modulePaths": modules,
        "classPaths": classes,
        "cwd": request.cwd.to_string_lossy(),
        "args": command_line(&request.args, cfg!(windows)),
        "vmArgs": command_line(&request.vm_args, cfg!(windows)),
        "console": "internalConsole",
        // The output comes through the protocol, which is UTF-8.
        "encoding": "UTF-8",
        "stopOnEntry": false,
        "shortenCommandLine": "none",
    });
    if let Some(java) = java.filter(|j| !j.is_empty()) {
        arguments["javaExec"] = json!(java);
    }
    arguments
}

/// The arguments of the `attach` request of java-debug, for a JVM that waits for a debugger on
/// `port` of this machine.
pub fn attach_arguments(name: &str, port: u16) -> Value {
    json!({
        "type": "java",
        "name": name,
        "request": "attach",
        "hostName": "localhost",
        "port": port,
        // Milliseconds: the JVM listens already.
        "timeout": 30_000,
        "projectName": "",
    })
}

#[cfg(test)]
#[path = "../../../../../test/features/debugging/adapters/java/launch.rs"]
mod tests;
