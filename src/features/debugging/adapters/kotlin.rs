//! Debugging Kotlin for the JVM with java-debug, the adapter of Java: the program of the file is
//! built and its class path asked of its build (a Gradle task the IDE adds with an init script,
//! `mvn dependency:build-classpath`, else `kotlinc` into a jar), then java-debug starts the class
//! of its `main` (`MainKt`) from that class path.

use super::{Adapter, Target, java};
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
    if package.is_empty() {
        class
    } else {
        format!("{package}.{class}")
    }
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

/// The `main` of a Kotlin file, built, then started by java-debug.
pub(super) fn prepare_file(
    target: &Target,
    file: &Path,
    progress: &dyn Fn(String),
) -> Result<Adapter, String> {
    let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
    let class = main_class(&text, file);
    let (cwd, paths) = class_path(file, &target.root, progress)?;
    java::prepare_class(target, class, paths, cwd, progress)
}

#[cfg(test)]
#[path = "../../../../test/features/debugging/adapters/kotlin_tests.rs"]
mod tests;
