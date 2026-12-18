//! What a run configuration asks to debug, read from its command: `java … Main args`,
//! `java Main.java`, `mvn exec:java -Dexec.mainClass=…`, `gradle run`…

use super::super::Config;
use std::path::{Path, PathBuf};

/// The program a request starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Main {
    /// A class by its full name (`shop.Main`, or `module/shop.Main`).
    Class(String),
    /// The class of a source file.
    File(PathBuf),
    /// The only class of the folder that has a `main`: the build tool knows which, not the
    /// command.
    Only,
}

/// What to debug, as a command says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub main: Main,
    /// The folder the program runs in.
    pub cwd: PathBuf,
    /// The arguments of the program.
    pub args: Vec<String>,
    /// The options of the Java machine (`-Dname=value`, `-Xmx1g`, `--enable-preview`).
    pub vm_args: Vec<String>,
    /// The class path of the command, for a class jdtls does not know.
    pub class_paths: Vec<PathBuf>,
}

/// The words of a command line, as PowerShell or a POSIX shell split them. None when the line
/// chains or pipes several commands.
pub fn words(line: &str) -> Option<Vec<String>> {
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\'' => {
                started = true;
                loop {
                    match chars.next()? {
                        // PowerShell doubles a quote inside quotes.
                        '\'' if chars.peek() == Some(&'\'') => {
                            chars.next();
                            word.push('\'');
                        }
                        '\'' => break,
                        other => word.push(other),
                    }
                }
            }
            '"' => {
                started = true;
                loop {
                    match chars.next()? {
                        '"' => break,
                        '\\' if chars.peek() == Some(&'"') => {
                            chars.next();
                            word.push('"');
                        }
                        other => word.push(other),
                    }
                }
            }
            // `'it'\''s'`: a quote between two quoted parts, for a POSIX shell.
            '\\' if chars.peek() == Some(&'\'') => {
                chars.next();
                word.push('\'');
            }
            ';' | '|' | '<' | '>' => return None,
            '&' if chars.peek() == Some(&'&') => return None,
            c if c.is_whitespace() => {
                if started || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                    started = false;
                }
            }
            other => word.push(other),
        }
    }
    if started || !word.is_empty() {
        words.push(word);
    }
    Some(words)
}

/// The folder a command line moves to before its program (`cd 'app' && …`,
/// `Set-Location -LiteralPath 'app'; …`), and the rest of the line.
fn folder(line: &str) -> (Option<String>, &str) {
    let line = line.trim();
    let (head, rest) = if let Some(rest) = line.strip_prefix("Set-Location ") {
        match rest.find(';') {
            Some(at) => (&rest[..at], &rest[at + 1..]),
            None => return (None, line),
        }
    } else if let Some(rest) = line.strip_prefix("cd ") {
        match rest.find("&&").or_else(|| rest.find(';')) {
            Some(at) => (&rest[..at], rest[at..].trim_start_matches(['&', ';'])),
            None => return (None, line),
        }
    } else {
        return (None, line);
    };
    let dir = words(head).and_then(|w| w.into_iter().rfind(|w| !w.starts_with('-')));
    (dir, rest.trim())
}

/// The name of a program without its folder and its extension, in lower case: `mvnw` for
/// `C:\shop\mvnw.cmd`.
fn program(word: &str) -> String {
    let name = word.rsplit(['/', '\\']).next().unwrap_or(word);
    let name = name.to_ascii_lowercase();
    for extension in [".exe", ".cmd", ".bat"] {
        if let Some(stem) = name.strip_suffix(extension) {
            return stem.to_string();
        }
    }
    name
}

/// What a run configuration debugs; None when its command does not name a Java program.
pub fn parse(config: &Config, root: &Path) -> Option<Request> {
    let (moved, line) = folder(&config.command);
    let mut cwd = root.join(&config.dir);
    if let Some(dir) = moved {
        cwd = cwd.join(dir);
    }
    let mut words = words(line)?;
    // PowerShell calls a quoted program with `&`.
    if words.first().is_some_and(|w| w == "&") {
        words.remove(0);
    }
    let (first, rest) = words.split_first()?;
    match program(first).as_str() {
        "java" => java(rest, cwd),
        "mvn" | "mvnw" | "mvnd" => maven(rest, cwd),
        "gradle" | "gradlew" => gradle(rest, cwd),
        _ => None,
    }
}

/// `java [options] Main [args]`, `java [options] Main.java [args]`, `java -m module/Main`.
fn java(words: &[String], cwd: PathBuf) -> Option<Request> {
    let mut vm_args = Vec::new();
    let mut class_paths = Vec::new();
    let mut words = words.iter();
    let main = loop {
        let word = words.next()?;
        match word.as_str() {
            "-cp" | "-classpath" | "--class-path" => {
                class_paths = std::env::split_paths(words.next()?)
                    .map(|p| cwd.join(p))
                    .collect();
            }
            "-m" | "--module" => break Main::Class(words.next()?.clone()),
            // A jar has no sources jdtls knows.
            "-jar" => return None,
            "-p"
            | "--module-path"
            | "--add-modules"
            | "--add-opens"
            | "--add-exports"
            | "--add-reads"
            | "--upgrade-module-path"
            | "--patch-module" => {
                vm_args.push(word.clone());
                vm_args.push(words.next()?.clone());
            }
            option if option.starts_with('-') => vm_args.push(word.clone()),
            file if file.to_ascii_lowercase().ends_with(".java") => {
                break Main::File(cwd.join(file));
            }
            class => break Main::Class(class.to_string()),
        }
    };
    Some(Request {
        main,
        cwd,
        args: words.cloned().collect(),
        vm_args,
        class_paths,
    })
}

/// The value of `-Dname=value` among the words.
fn property<'a>(words: &'a [String], name: &str) -> Option<&'a str> {
    words
        .iter()
        .find_map(|w| w.strip_prefix("-D")?.strip_prefix(name)?.strip_prefix('='))
}

/// The folder of the build file a command names (`-f app/pom.xml`, `-p app`), else `cwd`.
fn build_dir(words: &[String], flags: &[&str], cwd: PathBuf) -> PathBuf {
    let named = words
        .iter()
        .position(|w| flags.contains(&w.as_str()))
        .and_then(|at| words.get(at + 1));
    match named {
        Some(path) => {
            let path = cwd.join(path);
            if path.extension().is_some() {
                path.parent().map(Path::to_path_buf).unwrap_or(path)
            } else {
                path
            }
        }
        None => cwd,
    }
}

/// `mvn exec:java -Dexec.mainClass=shop.Main`, `mvn spring-boot:run`.
fn maven(words: &[String], cwd: PathBuf) -> Option<Request> {
    let goal = |name: &str| words.iter().any(|w| w == name || w.ends_with(name));
    let class = property(words, "exec.mainClass")
        .or_else(|| property(words, "spring-boot.run.main-class"))
        .or_else(|| property(words, "start-class"));
    let main = match class {
        Some(class) => Main::Class(class.to_string()),
        None if goal("exec:java") || goal("spring-boot:run") => Main::Only,
        None => return None,
    };
    let args = property(words, "exec.args")
        .or_else(|| property(words, "spring-boot.run.arguments"))
        .and_then(self::words)
        .unwrap_or_default();
    Some(Request {
        main,
        cwd: build_dir(words, &["-f", "--file"], cwd),
        args,
        vm_args: Vec::new(),
        class_paths: Vec::new(),
    })
}

/// `gradle run --args='a b'`, `gradlew :app:bootRun`.
fn gradle(words: &[String], cwd: PathBuf) -> Option<Request> {
    let task = words.iter().find(|w| {
        let name = w.rsplit(':').next().unwrap_or(w);
        !w.starts_with('-') && (name == "run" || name == "bootRun")
    })?;
    let cwd = build_dir(words, &["-p", "--project-dir"], cwd);
    // `:app:run` runs the project of the folder `app`.
    let path: Vec<&str> = task.split(':').filter(|p| !p.is_empty()).collect();
    let module: PathBuf = path[..path.len() - 1].iter().collect();
    let args = words
        .iter()
        .enumerate()
        .find_map(|(at, w)| match w.strip_prefix("--args") {
            Some("") => words.get(at + 1).map(String::as_str),
            Some(value) => value.strip_prefix('='),
            None => None,
        })
        .and_then(self::words)
        .unwrap_or_default();
    let class = words.iter().find_map(|w| w.strip_prefix("-PmainClass="));
    Some(Request {
        main: class.map_or(Main::Only, |c| Main::Class(c.to_string())),
        cwd: cwd.join(module),
        args,
        vm_args: Vec::new(),
        class_paths: Vec::new(),
    })
}

#[cfg(test)]
#[path = "../../../../../test/features/debugging/adapters/java/config.rs"]
mod tests;
