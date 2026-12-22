//! Debugging Kotlin for the JVM with java-debug, the adapter of Java: the program of the file is
//! built and its class path asked of its build (a Gradle task the IDE adds with an init script,
//! `mvn dependency:build-classpath`, else `kotlinc` into a jar), then java-debug starts the class
//! of its `main` (`MainKt`) from that class path.
//!
//! A test is debugged through its build: Gradle (`test --debug-jvm`) or Maven
//! (`-Dmaven.surefire.debug`) start the JVM of the tests waiting for a debugger on a port they
//! write, and java-debug attaches to it.
//!
//! java-debug places a breakpoint by reading its file as Java, to find the class of its line:
//! a Kotlin file is no Java, so its breakpoints are given in Java files the IDE writes, one per
//! class of the top of the file (`breakpoint_sources`). In each, the line of a breakpoint holds
//! a statement in a class of the name the Kotlin compiler gives the code of that line (`AppKt`
//! for the functions of the file, `Shop$Cart`, `Shop$Companion`); java-debug then places the
//! breakpoint in that class, and in those whose name follows it with `$` (lambdas, local and
//! anonymous classes), by the line tables of the JVM, which are those of the Kotlin file.

use super::{Adapter, Target, companion, java};
use crate::features::testing::command::{Request, plan as test_plan};
use crate::languages::{
    kotlin::analysis::{SPEC, package},
    lexical::{self, Kind},
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
};

/// What builds the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Build {
    /// `top` has the settings of the build; `project` is the path of the module (`:app`, or `:`
    /// for the root).
    Gradle {
        top: PathBuf,
        project: String,
    },
    Maven {
        module: PathBuf,
    },
    /// The file alone, with `kotlinc`.
    Kotlinc,
}

/// The line the task of the init script writes the class path on.
const MARK: &str = "ATELIER_CLASSPATH=";

/// The init script of Gradle that adds to each module with a `main` source set a task that
/// compiles it and writes its class path at run time.
pub const INIT_SCRIPT: &str = r#"allprojects {
    afterEvaluate { project ->
        def sets = project.extensions.findByName('sourceSets')
        if (sets != null && sets.findByName('main') != null) {
            project.tasks.register('atelierClasspath') {
                dependsOn 'classes'
                doLast {
                    println 'ATELIER_CLASSPATH=' + sets.main.runtimeClasspath.asPath
                }
            }
        }
    }
}
"#;

/// The build of a Kotlin file: the module of Gradle or of Maven around it, else `kotlinc`.
pub fn build_of(file: &Path, root: &Path) -> Build {
    let up = || file.ancestors().skip(1).take_while(|d| d.starts_with(root));
    let gradle =
        |d: &Path| d.join("build.gradle.kts").is_file() || d.join("build.gradle").is_file();
    if let Some(module) = up().find(|d| gradle(d)) {
        let settings = |d: &Path| {
            d.join("settings.gradle.kts").is_file() || d.join("settings.gradle").is_file()
        };
        let top = (module.ancestors())
            .take_while(|d| d.starts_with(root))
            .filter(|d| settings(d))
            .last()
            .unwrap_or(module);
        let mut project = String::new();
        for part in module
            .strip_prefix(top)
            .unwrap_or(Path::new(""))
            .components()
        {
            project.push(':');
            project.push_str(&part.as_os_str().to_string_lossy());
        }
        if project.is_empty() {
            project.push(':');
        }
        return Build::Gradle {
            top: top.to_path_buf(),
            project,
        };
    }
    if let Some(module) = up().find(|d| d.join("pom.xml").is_file()) {
        return Build::Maven {
            module: module.to_path_buf(),
        };
    }
    Build::Kotlinc
}

/// The class the `main` of a file is compiled into: `<package>.<File>Kt`, or the name of its
/// `@file:JvmName`.
pub fn main_class(text: &str, file: &Path) -> String {
    let (package, class) = file_class(text, file);
    if package.is_empty() {
        class
    } else {
        format!("{package}.{class}")
    }
}

/// The package of a file, and the class its functions and properties are compiled into
/// (`<File>Kt`, or the name of its `@file:JvmName`).
fn file_class(text: &str, file: &Path) -> (String, String) {
    let mut package = String::new();
    let mut named = None;
    for line in text.lines().map(str::trim) {
        if let Some(rest) = line.strip_prefix("@file:JvmName(") {
            named = rest.split('"').nth(1).map(str::to_string);
        } else if let Some(rest) = line.strip_prefix("package ") {
            package = rest.trim_end_matches(';').trim().to_string();
            break;
        } else if line.starts_with("import ")
            || line.starts_with("fun ")
            || line.starts_with("class ")
        {
            break;
        }
    }
    let class = named.unwrap_or_else(|| {
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let mut chars = stem.chars();
        let first: String = chars
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default();
        let rest: String = chars
            .map(|c| {
                if c.is_alphanumeric() || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        format!("{first}{rest}Kt")
    });
    (package, class)
}

/// What a `{` of a Kotlin file opens.
enum Block {
    /// The body of a class, an interface or an object, by the name the JVM gives it, without
    /// its package (`Shop$Cart`).
    Type(String),
    Code,
}

/// The class of the JVM the code of each line of a Kotlin file is compiled into, without the
/// package: `AppKt` outside the classes, `Shop`, `Shop$Cart`, `Shop$Companion` in them. The code
/// of a function stays in the class of the function: its lambdas and its local classes have a
/// name that follows it with `$`.
pub fn line_classes(text: &str, file: &Path) -> Vec<String> {
    let (_, facade) = file_class(text, file);
    let starts: Vec<usize> = std::iter::once(0)
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .collect();
    let line_of = |offset: usize| starts.partition_point(|&s| s <= offset) - 1;
    let mut lines: Vec<Option<String>> = vec![None; starts.len()];
    let tokens = lexical::lex(text, &SPEC).tokens;
    let mut blocks: Vec<Block> = Vec::new();
    // A class named, whose body has not started: the line it is on, its name.
    let mut header: Option<(usize, String)> = None;
    let mut parens = 0usize;
    let mut companion = false;
    let punct = |i: usize, c: char| tokens.get(i).is_some_and(|t| t.kind == Kind::Punct(c));
    for (i, token) in tokens.iter().enumerate() {
        let line = line_of(token.range.start);
        // A header goes on over the lines while it is in parentheses, or what follows needs it.
        if let Some((at, _)) = &header
            && line > *at
            && parens == 0
            && !matches!(
                token.kind,
                Kind::Punct('{' | ':' | ',' | '(' | ')' | '<' | '>' | '.')
            )
            && !(i > 0 && (punct(i - 1, ':') || punct(i - 1, ',')))
            && !matches!(lexical::word(text, token), "where" | "constructor" | "by")
        {
            header = None;
        }
        let in_code = blocks.iter().any(|b| matches!(b, Block::Code));
        match token.kind {
            Kind::Punct('{') => {
                blocks.push(match header.take() {
                    Some((_, name)) => Block::Type(name),
                    None => Block::Code,
                });
                companion = false;
            }
            Kind::Punct('}') => {
                blocks.pop();
                companion = false;
            }
            Kind::Punct('(') => parens += 1,
            Kind::Punct(')') => parens = parens.saturating_sub(1),
            Kind::Word if !in_code => {
                let word = lexical::word(text, token);
                // `Shop::class`, `x.object`.
                let member = i > 0 && (punct(i - 1, ':') || punct(i - 1, '.'));
                match word {
                    "companion" if !member => companion = true,
                    "class" | "interface" | "object" if !member => {
                        let named = tokens.get(i + 1).filter(|t| t.kind == Kind::Word);
                        let name = match named {
                            Some(t) => Some(lexical::word(text, t).to_string()),
                            None if word == "object" && companion => Some("Companion".into()),
                            // `object : Listener {`: an expression, in the class around it.
                            None => None,
                        };
                        if let Some(name) = name {
                            let outer = blocks.iter().rev().find_map(|b| match b {
                                Block::Type(name) => Some(name.as_str()),
                                Block::Code => None,
                            });
                            let full = match outer {
                                Some(outer) => format!("{outer}${name}"),
                                None => name,
                            };
                            // Its line (its constructor) is its own, after its modifiers.
                            lines[line] = Some(full.clone());
                            header = Some((line, full));
                        }
                        companion = false;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        if lines[line].is_none() {
            let current = (header.as_ref().map(|(_, name)| name.as_str()))
                .or_else(|| {
                    blocks.iter().rev().find_map(|b| match b {
                        Block::Type(name) => Some(name.as_str()),
                        Block::Code => None,
                    })
                })
                .unwrap_or(&facade);
            lines[line] = Some(current.to_string());
        }
    }
    // A line without code is in the class of the line before it.
    let mut last = facade.clone();
    lines
        .into_iter()
        .map(|line| {
            if let Some(class) = line {
                last = class;
            }
            last.clone()
        })
        .collect()
}

/// The Java text java-debug is given the breakpoints of one class of the top of a Kotlin file
/// as: on the line (0-based) of each breakpoint, a statement in an initializer of a class named
/// as `classes` names the class of that line (`Shop$Cart`: `class Cart` in `class Shop`).
/// `lines` are the lines of the breakpoints, in the order of the text.
pub fn java_text(package: &str, classes: &[String], lines: &[usize]) -> String {
    let last = lines.iter().copied().max().unwrap_or(0);
    let mut rows = vec![String::new(); last + 1];
    let mut open: Vec<&str> = Vec::new();
    for &line in lines {
        let class = classes
            .get(line)
            .or(classes.last())
            .map_or("", String::as_str);
        let names: Vec<&str> = class.split('$').filter(|n| !n.is_empty()).collect();
        let kept = (open.iter().zip(&names))
            .take_while(|(a, b)| a == b)
            .count();
        let mut row = String::new();
        if !open.is_empty() {
            // The initializer of the breakpoint before, then the classes left.
            row.push_str("} ");
            row.push_str(&"} ".repeat(open.len() - kept));
        }
        for name in &names[kept..] {
            row.push_str(&format!("class {name} {{ "));
        }
        row.push_str("{ hashCode();");
        rows[line] = row;
        open = names;
    }
    if !open.is_empty() {
        let end = &mut rows[last];
        end.push_str(" }");
        end.push_str(&" }".repeat(open.len()));
    }
    if !package.is_empty() {
        rows[0] = format!("package {package}; {}", rows[0])
            .trim_end()
            .to_string();
    }
    rows.join("\n")
}

/// The breakpoints of a Kotlin file (0-based `lines`), as java-debug is given them: a Java file
/// for each class of the top of the file they are in, with the indices of the breakpoints it
/// holds. None when the files cannot be written.
pub fn breakpoint_sources(file: &Path, lines: &[usize]) -> Option<Vec<(PathBuf, Vec<usize>)>> {
    let text = std::fs::read_to_string(file).ok()?;
    let (package, _) = file_class(&text, file);
    let classes = line_classes(&text, file);
    let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by_key(|&i| lines[i]);
    for i in order {
        let class = classes.get(lines[i]).or(classes.last())?;
        let top = class.split('$').next().unwrap_or(class).to_string();
        match groups.iter_mut().find(|(name, _)| *name == top) {
            Some((_, indices)) => indices.push(i),
            None => groups.push((top, vec![i])),
        }
    }
    let folder = shadow_folder(file);
    std::fs::create_dir_all(&folder).ok()?;
    let mut sources = Vec::new();
    for (top, indices) in groups {
        let at: Vec<usize> = indices.iter().map(|&i| lines[i]).collect();
        let path = folder.join(format!("{top}.java"));
        std::fs::write(&path, java_text(&package, &classes, &at)).ok()?;
        sources.push((path, indices));
    }
    Some(sources)
}

/// The folder of the Java files of the breakpoints of a Kotlin file, for this window of the IDE.
fn shadow_folder(file: &Path) -> PathBuf {
    use std::hash::BuildHasher;
    let hash = foldhash::fast::FixedState::with_seed(0).hash_one(file);
    temporary("breakpoints").join(format!("{hash:016x}"))
}

/// The task of the init script for a module (`:atelierClasspath`, `:app:atelierClasspath`).
pub fn gradle_args(project: &str, init: &Path) -> Vec<String> {
    let task = match project {
        ":" => ":atelierClasspath".to_string(),
        module => format!("{module}:atelierClasspath"),
    };
    vec![
        "-q".into(),
        "--console=plain".into(),
        "--no-configuration-cache".into(),
        "-I".into(),
        init.to_string_lossy().into_owned(),
        task,
    ]
}

/// The class path the task wrote, from the output of Gradle.
pub fn written_class_path(output: &str) -> Option<Vec<PathBuf>> {
    let line = output.lines().find_map(|l| l.trim().strip_prefix(MARK))?;
    Some(std::env::split_paths(line.trim()).collect())
}

/// Runs a program of the build; its output when it went well, else an error with its last lines.
fn run(program: &str, args: &[String], dir: &Path, root: &Path) -> Result<String, String> {
    // `gradle` and `mvn` are batch files on Windows, which only a search of the PATH finds.
    let found = match program.contains(['/', '\\']) {
        true => None,
        false => super::on_path(program),
    };
    let output = super::hidden(
        found
            .as_deref()
            .map_or(std::ffi::OsStr::new(program), Path::as_os_str),
    )
    .args(args)
    .current_dir(dir)
    .envs(super::environment(root))
    .stdin(Stdio::null())
    .output()
    .map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => {
            trf!("testing.program_not_found", program = program)
        }
        _ => format!("{program}: {e}"),
    })?;
    let out = String::from_utf8_lossy(&output.stdout).into_owned();
    if output.status.success() {
        return Ok(out);
    }
    let said = format!("{out}\n{}", String::from_utf8_lossy(&output.stderr));
    let lines: Vec<&str> = said.lines().filter(|l| !l.trim().is_empty()).collect();
    Err(trf!(
        "debugging.adapters.build_failed",
        errors = lines[lines.len().saturating_sub(15)..].join("\n")
    ))
}

/// A file of the temporary folder for this window of the IDE.
fn temporary(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("atelier-{}-{name}", std::process::id()))
}

/// Builds the program of `file`: the folder it runs in and its class path.
fn class_path(
    file: &Path,
    root: &Path,
    progress: &dyn Fn(String),
) -> Result<(PathBuf, Vec<PathBuf>), String> {
    progress(tr!("debugging.adapters.building_kotlin").into());
    match build_of(file, root) {
        Build::Gradle { top, project } => {
            let init = temporary("classpath.gradle");
            std::fs::write(&init, INIT_SCRIPT).map_err(|e| e.to_string())?;
            let program = crate::plugins::builtins::gradle::program(&top);
            let output = run(&program, &gradle_args(&project, &init), &top, root);
            let _ = std::fs::remove_file(&init);
            let paths = written_class_path(&output?)
                .ok_or_else(|| tr!("debugging.adapters.no_class_path").to_string())?;
            let module = match project.as_str() {
                ":" => top.clone(),
                p => top.join(p.trim_start_matches(':').replace(':', "/")),
            };
            Ok((module, paths))
        }
        Build::Maven { module } => {
            let list = temporary("classpath.txt");
            let program = crate::plugins::builtins::maven::program(&module, root);
            let args = vec![
                "-q".to_string(),
                "compile".into(),
                "dependency:build-classpath".into(),
                format!("-Dmdep.outputFile={}", list.to_string_lossy()),
                "-Dmdep.includeScope=runtime".into(),
            ];
            run(&program, &args, &module, root)?;
            let text = std::fs::read_to_string(&list).unwrap_or_default();
            let _ = std::fs::remove_file(&list);
            let mut paths = vec![module.join("target").join("classes")];
            paths.extend(std::env::split_paths(text.trim()).filter(|p| !p.as_os_str().is_empty()));
            Ok((module, paths))
        }
        Build::Kotlinc => {
            let kotlinc = ["kotlinc", "kotlinc-jvm"]
                .iter()
                .find_map(|n| crate::languages::downloads::on_path(&[n]))
                .ok_or_else(|| tr!("debugging.adapters.no_kotlinc").to_string())?;
            let stem = file.file_stem().unwrap_or_default().to_string_lossy();
            let jar = temporary(&format!("{stem}.jar"));
            let args = vec![
                file.to_string_lossy().into_owned(),
                "-include-runtime".into(),
                "-d".into(),
                jar.to_string_lossy().into_owned(),
            ];
            let dir = file.parent().unwrap_or(root);
            run(&kotlinc.to_string_lossy(), &args, dir, root)?;
            Ok((dir.to_path_buf(), vec![jar]))
        }
    }
}

/// The `main` of a Kotlin file, built, then started by java-debug; or its tests: the one of the
/// caret, else those of the file when it has no `main`.
pub(super) fn prepare_file(
    target: &Target,
    file: &Path,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    use crate::features::testing::targets::{self, Kind};
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let found = targets::find(file, "kt", &text);
    let at_caret = (target.line)
        .and_then(|line| found.iter().rfind(|t| t.line <= line))
        .is_some_and(|t| t.kind != Kind::Main);
    let has_main = found.iter().any(|t| t.kind == Kind::Main);
    if at_caret || (!has_main && found.iter().any(|t| t.kind == Kind::Test)) {
        return prepare_tests(target, file, &text, progress);
    }
    let class = main_class(&text, file);
    let (cwd, paths) = class_path(file, &target.root, progress)?;
    let roots = source_roots(file, &package(&text), &cwd);
    let mut adapter = java::prepare_class(target, class, paths, cwd, progress)?;
    adapter.arguments["sourcePaths"] = json!(roots);
    Ok(adapter)
}

/// The folders of the sources java-debug finds a Kotlin file of a frame in, by its package
/// path (`com/acme/App.kt`): the one of `file`, and those of the module.
pub fn source_roots(file: &Path, package: &str, module: &Path) -> Vec<String> {
    let mut roots = Vec::new();
    let mut dir = file.parent().map(Path::to_path_buf);
    for part in package.split('.').filter(|p| !p.is_empty()).rev() {
        dir = dir.filter(|d| d.file_name().is_some_and(|n| n == part));
        dir = dir.and_then(|d| d.parent().map(Path::to_path_buf));
    }
    roots.extend(dir);
    for set in ["main", "test"] {
        for language in ["kotlin", "java"] {
            let folder = module.join("src").join(set).join(language);
            if folder.is_dir() && !roots.contains(&folder) {
                roots.push(folder);
            }
        }
    }
    (roots.iter())
        .map(|r| r.to_string_lossy().into_owned())
        .collect()
}

/// The arguments of the run of the tests of a build, with its JVM waiting for a debugger.
pub fn debug_args(build: &Build, mut args: Vec<String>) -> Vec<String> {
    match build {
        // An option of the `test` task, which the arguments end with.
        Build::Gradle { .. } => args.push("--debug-jvm".into()),
        Build::Maven { .. } => args.insert(0, "-Dmaven.surefire.debug".into()),
        Build::Kotlinc => {}
    }
    args
}

/// The port a JVM waits for a debugger on, from the line it writes then:
/// `Listening for transport dt_socket at address: 5005`.
pub fn listening_port(line: &str) -> Option<u16> {
    let (_, address) = line.split_once("Listening for transport dt_socket at address:")?;
    let port = address.trim().rsplit(':').next()?;
    let digits: String = port.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok().filter(|p| *p != 0)
}

/// The tests of a Kotlin file run by its build, java-debug attached to their JVM.
fn prepare_tests(
    target: &Target,
    file: &Path,
    text: &str,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    let build = build_of(file, &target.root);
    let module = match &build {
        Build::Gradle { top, project } => match project.as_str() {
            ":" => top.clone(),
            p => top.join(p.trim_start_matches(':').replace(':', "/")),
        },
        Build::Maven { module } => module.clone(),
        Build::Kotlinc => return Err(tr!("debugging.adapters.kotlin_tests_need_build").into()),
    };
    let picks = super::test_picks(file, "kt", text, target.line);
    let title = (file.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let request = Request {
        root: target.root.clone(),
        near: Some(file.to_path_buf()),
        picks,
        title,
        coverage: false,
    };
    let plan = test_plan(&request)?;
    let args = debug_args(&build, plan.args.clone());
    let env = super::test_env(&plan, &target.root);
    progress(trf!(
        "debugging.adapters.starting_tests",
        command = format!("{} {}", plan.program, args.join(" "))
    ));
    let (port, companion) = companion::start(
        Path::new(&plan.program),
        &args,
        &plan.places.dir,
        &env,
        progress,
        listening_port,
        |output| trf!("debugging.adapters.no_test_process", output = output),
    )?;
    let mut adapter = java::prepare_attach(target, port, module.clone(), progress)?;
    adapter.arguments["sourcePaths"] = json!(source_roots(file, &package(text), &module));
    adapter.companion = Some(companion);
    Ok(adapter)
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/kotlin_tests.rs"]
mod tests;
