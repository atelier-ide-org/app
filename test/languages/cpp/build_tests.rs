use super::*;
use serde_json::json;
use std::fs;

/// A folder of the temporary directory, removed at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let root = std::env::temp_dir().join(format!("atelier-cpp-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).expect("folder");
        for (file, text) in files {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("folder")).expect("folder");
            fs::write(path, text).expect("file");
        }
        Self(root)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_build_of_a_file_is_the_one_of_its_project() {
    let folder = Folder::new(
        "systems",
        &[
            ("cmake/CMakeLists.txt", "project(a)\n"),
            ("cmake/src/CMakeLists.txt", "add_executable(a main.cpp)\n"),
            ("cmake/src/main.cpp", ""),
            ("make/Makefile", "app: main.c\n"),
            ("make/main.c", ""),
            ("meson/meson.build", "project('m', 'c')\n"),
            ("meson/src/main.c", ""),
            ("alone/hello.cpp", ""),
        ],
    );
    let root = &folder.0;
    assert_eq!(
        system_of(&root.join("cmake/src/main.cpp"), root),
        System::CMake {
            source: root.join("cmake"),
            build: root.join("cmake").join("build"),
        }
    );
    assert_eq!(
        system_of(&root.join("make/main.c"), root),
        System::Make {
            dir: root.join("make")
        }
    );
    assert_eq!(
        system_of(&root.join("meson/src/main.c"), root),
        System::Meson {
            source: root.join("meson"),
            build: root.join("meson").join("builddir"),
        }
    );
    assert_eq!(
        system_of(&root.join("alone/hello.cpp"), root),
        System::Single
    );
}

#[test]
fn the_compiler_is_clang_then_gcc_then_msvc() {
    let folder = Folder::new("compilers", &[]);
    let dir = |name: &str, files: &[&str]| {
        let dir = folder.0.join(name);
        fs::create_dir_all(&dir).unwrap();
        for file in files {
            fs::write(dir.join(file), "").unwrap();
        }
        dir
    };
    let gnu = dir("gnu", &["gcc", "g++"]);
    let llvm = dir("llvm", &["clang", "clang++"]);
    let msvc = dir("msvc", &["cl.exe", "gcc.exe"]);
    let found = find_compiler(true, &[gnu.clone(), llvm.clone()], false, None).unwrap();
    assert_eq!(found.family, Family::Clang);
    assert_eq!(found.program, llvm.join("clang++"));
    let found = find_compiler(false, std::slice::from_ref(&gnu), false, None).unwrap();
    assert_eq!(
        (found.family, found.program),
        (Family::Gcc, gnu.join("gcc"))
    );
    // On Windows the programs end with `.exe`; `cl` is not looked for elsewhere.
    let found = find_compiler(false, std::slice::from_ref(&msvc), true, None).unwrap();
    assert_eq!(found.family, Family::Gcc);
    let cl_only = dir("cl", &["cl.exe"]);
    let found = find_compiler(true, std::slice::from_ref(&cl_only), true, None).unwrap();
    assert_eq!((found.family, found.vcvars), (Family::Msvc, None));
    assert_eq!(find_compiler(true, &[cl_only], false, None), None);
    // Without a compiler on the PATH, the one of Visual Studio through its environment.
    let vcvars = vcvars_of(Path::new("C:/VS"));
    assert!(vcvars.ends_with("VC/Auxiliary/Build/vcvars64.bat"));
    let found = find_compiler(true, &[], true, Some(vcvars.clone())).unwrap();
    assert_eq!(found.family, Family::Msvc);
    assert_eq!(found.vcvars, Some(vcvars));
    assert_eq!(find_compiler(true, &[], false, None), None);
}

#[test]
fn a_file_alone_is_compiled_with_debug_information() {
    let file = Path::new("/p/src/hello.cpp");
    let output = output_of(file, Path::new("/tmp"), false);
    assert!(output.starts_with("/tmp/atelier-cpp"));
    assert_eq!(output.file_name().unwrap(), "hello");
    assert_eq!(output_of(file, Path::new("/tmp"), false), output);
    assert_ne!(
        output_of(Path::new("/q/hello.cpp"), Path::new("/tmp"), false),
        output
    );
    assert_eq!(
        output_of(file, Path::new("/tmp"), true)
            .file_name()
            .unwrap(),
        "hello.exe"
    );
    let gcc = Compiler {
        family: Family::Gcc,
        program: "g++".into(),
        vcvars: None,
    };
    let out = Path::new("/tmp/x/hello");
    assert_eq!(
        compile_args(&gcc, file, out),
        [
            &*file.to_string_lossy(),
            "-g",
            "-O0",
            "-o",
            &*out.to_string_lossy()
        ]
    );
    let msvc = Compiler {
        family: Family::Msvc,
        program: "cl".into(),
        vcvars: None,
    };
    let args = compile_args(
        &msvc,
        Path::new("C:/p/hello.cpp"),
        Path::new("C:/t/hello.exe"),
    );
    assert!(args.contains(&"/Zi".to_string()));
    assert!(args.contains(&"/diagnostics:column".to_string()));
    assert!(args.contains(&"/FeC:/t/hello.exe".to_string()));
    assert_eq!(args.last().unwrap(), "C:/p/hello.cpp");
}

#[test]
fn msvc_compiles_in_the_environment_of_visual_studio() {
    let script = msvc_script(
        Path::new("C:/Program Files/VS/vcvars64.bat"),
        &["/Zi".into(), "C:/my code/a.cpp".into()],
    );
    assert_eq!(
        script,
        "@echo off\r\ncall \"C:/Program Files/VS/vcvars64.bat\" >nul || exit /b 1\r\ncl /Zi \"C:/my code/a.cpp\" || exit /b 1\r\n"
    );
}

#[test]
fn the_file_api_names_the_executable_of_the_file() {
    let source = Path::new("/p");
    let build = Path::new("/p/build");
    let target = json!({
        "type": "EXECUTABLE",
        "sources": [{"path": "src/util.cpp"}, {"path": "src/main.cpp"}],
        "artifacts": [{"path": "src/app"}],
    });
    assert_eq!(
        target_program(&target, source, build, Path::new("/p/src/main.cpp")),
        Some(PathBuf::from("/p/build/src/app"))
    );
    assert_eq!(
        target_program(&target, source, build, Path::new("/p/src/other.cpp")),
        None
    );
    let library = json!({"type": "STATIC_LIBRARY", "sources": [{"path": "src/main.cpp"}]});
    assert_eq!(
        target_program(&library, source, build, Path::new("/p/src/main.cpp")),
        None
    );
}

#[test]
fn the_file_api_is_read_from_its_last_answer() {
    let folder = Folder::new("fileapi", &[("src/main.cpp", "")]);
    let source = &folder.0;
    let build = source.join("build");
    let reply = build.join(".cmake/api/v1/reply");
    fs::create_dir_all(&reply).unwrap();
    let write = |name: &str, value: serde_json::Value| {
        fs::write(reply.join(name), value.to_string()).unwrap();
    };
    write(
        "index-2024.json",
        json!({"reply": {"codemodel-v2": {"jsonFile": "codemodel-v2-1.json"}}}),
    );
    write(
        "codemodel-v2-1.json",
        json!({"configurations": [
            {"name": "Release", "targets": [{"jsonFile": "target-release.json"}]},
            {"name": "Debug", "targets": [{"jsonFile": "target-lib.json"}, {"jsonFile": "target-app.json"}]},
        ]}),
    );
    write(
        "target-lib.json",
        json!({"type": "SHARED_LIBRARY", "sources": [{"path": "src/main.cpp"}], "artifacts": [{"path": "lib.so"}]}),
    );
    write(
        "target-app.json",
        json!({"type": "EXECUTABLE", "sources": [{"path": "src/main.cpp"}], "artifacts": [{"path": "Debug/app.exe"}]}),
    );
    assert_eq!(
        cmake_program(source, &build, &source.join("src/main.cpp")),
        Some(build.join("Debug/app.exe"))
    );
    assert_eq!(cmake_program(source, &build, &source.join("x.cpp")), None);
}

#[test]
fn a_build_file_declares_the_executable_of_a_file() {
    let cmake = "# add_executable(old old.cpp)\nadd_library(core core.cpp)\nadd_executable(app WIN32\n  src/main.cpp util.cpp)\nadd_executable(tool tool.cpp)\nadd_executable(alias ALIAS app)\n";
    let declared = |text, file| declared_executable(text, "add_executable", Path::new(file));
    assert_eq!(declared(cmake, "/p/src/main.cpp"), Some("app".into()));
    assert_eq!(declared(cmake, "/p/tool.cpp"), Some("tool".into()));
    assert_eq!(declared(cmake, "/p/other.cpp"), None);
    // The only executable, whatever its sources say (`${SOURCES}`).
    assert_eq!(
        declared("add_executable(demo ${SOURCES})", "/p/a.cpp"),
        Some("demo".into())
    );
    let meson = "project('x', 'c')\nexe = executable('hello', 'hello.c', install : true)\n";
    assert_eq!(
        declared_executable(meson, "executable", Path::new("/p/hello.c")),
        Some("hello".into())
    );
}

#[test]
fn cmake_is_configured_once_then_built_in_debug() {
    let folder = Folder::new(
        "cmake",
        &[
            ("CMakeLists.txt", "project(x)\nenable_testing()\n"),
            ("src/CMakeLists.txt", "add_executable(app main.cpp)\n"),
            ("src/main.cpp", "int main() {}\n"),
        ],
    );
    let source = &folder.0;
    let build = source.join("build");
    let steps = cmake_steps(source, &build);
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].program, "cmake");
    assert!(
        steps[0]
            .args
            .contains(&"-DCMAKE_BUILD_TYPE=Debug".to_string())
    );
    assert!(
        steps[0]
            .args
            .contains(&"-DCMAKE_EXPORT_COMPILE_COMMANDS=ON".to_string())
    );
    assert_eq!(steps[1].args, ["--build", "build", "--config", "Debug"]);
    fs::create_dir_all(build.join(".cmake/api/v1/reply")).unwrap();
    fs::write(build.join("CMakeCache.txt"), "").unwrap();
    assert_eq!(cmake_steps(source, &build).len(), 1);
    let file = source.join("src/main.cpp");
    let places = cmake_candidates(source, &build, &file, false);
    assert_eq!(places[0], build.join("src").join("app"));
    assert_eq!(places[1], build.join("src").join("Debug").join("app"));
    assert!(enables_testing(source, &file));
    assert!(!enables_testing(&source.join("src"), &file));
}

#[test]
fn meson_says_where_its_programs_are() {
    let targets = json!([
        {"type": "static library", "filename": ["/b/libx.a"], "target_sources": [{"sources": ["/s/main.c"]}]},
        {"type": "executable", "filename": ["/b/app"], "target_sources": [{"sources": ["/s/util.c", "/s/main.c"]}]},
    ]);
    assert_eq!(
        meson_program(&targets, Path::new("/s/main.c")),
        Some(PathBuf::from("/b/app"))
    );
    assert_eq!(meson_program(&targets, Path::new("/s/other.c")), None);
}

#[test]
fn the_default_goal_of_a_makefile() {
    assert_eq!(
        default_goal("CC := gcc\napp: main.o\n\t$(CC) -o app main.o\n"),
        Some("app".into())
    );
    assert_eq!(
        default_goal("all: hello\nhello: hello.c\n"),
        Some("hello".into())
    );
    assert_eq!(default_goal("all: a b\n"), None);
    assert_eq!(
        default_goal(".PHONY: all\nall: demo\n"),
        Some("demo".into())
    );
    assert_eq!(
        default_goal(".DEFAULT_GOAL := tool\napp:\ntool:\n"),
        Some("tool".into())
    );
    assert_eq!(default_goal("main.o: main.c\n"), None);
    assert_eq!(default_goal("%.o: %.c\n"), None);
    assert_eq!(default_goal("# nothing\n"), None);
    let dirs = [PathBuf::from("/none")];
    assert_eq!(make_program(&dirs, true), "make");
}

#[test]
fn a_file_alone_runs_once_compiled() {
    let folder = Folder::new("alone", &[("src/hello.c", "int main() {}\n")]);
    let root = &folder.0;
    let file = root.join("src/hello.c");
    let gcc = |cpp: bool| {
        assert!(!cpp);
        Some(Compiler {
            family: Family::Gcc,
            program: "/usr/bin/gcc".into(),
            vcvars: None,
        })
    };
    let temp = root.join("tmp");
    let build = plan_with(&file, root, &gcc, &temp, false).expect("plan");
    assert_eq!(build.system, System::Single);
    assert_eq!(build.steps.len(), 1);
    assert_eq!(build.steps[0].program, "/usr/bin/gcc");
    assert_eq!(build.steps[0].dir, root.join("src"));
    assert_eq!(build.program, [output_of(&file, &temp, false)]);
    assert_eq!(build.cwd, root.join("src"));
    let none = |_: bool| None;
    assert!(plan_with(&file, root, &none, &temp, false).is_err());
    // MSVC through its environment: a batch file next to the program.
    let msvc = |_: bool| {
        Some(Compiler {
            family: Family::Msvc,
            program: "cl".into(),
            vcvars: Some("C:/VS/vcvars64.bat".into()),
        })
    };
    let build = plan_with(&file, root, &msvc, &temp, true).expect("plan");
    let script = PathBuf::from(&build.steps[0].program);
    assert_eq!(script.file_name().unwrap(), "build.bat");
    assert!(
        fs::read_to_string(&script)
            .unwrap()
            .contains("vcvars64.bat")
    );
}

#[test]
fn the_run_builds_then_runs() {
    let root = Path::new("/p");
    let build = Build {
        system: System::Single,
        steps: vec![Step {
            program: "gcc".into(),
            args: vec!["a.c".into()],
            dir: root.to_path_buf(),
        }],
        program: vec![PathBuf::from("/t/a")],
        cwd: root.to_path_buf(),
    };
    let line = run_line(&build, root, cfg!(windows));
    let compile = crate::plugins::shell_command("gcc", &["a.c".into()]);
    let run = crate::plugins::shell_command(&PathBuf::from("/t/a").to_string_lossy(), &[]);
    assert_eq!(line, chain(&[compile, run], cfg!(windows)));
    assert_eq!(
        chain(&["a".into(), "b".into(), "c".into()], false),
        "a && b && c"
    );
    assert_eq!(
        chain(&["a".into(), "b".into(), "c".into()], true),
        "a; if ($?) { b; if ($?) { c } }"
    );
    // A program of the project: the first of its places that exists.
    let cmake = Build {
        system: System::CMake {
            source: root.into(),
            build: root.join("build"),
        },
        program: vec![
            PathBuf::from("/p/build/app"),
            PathBuf::from("/p/build/Debug/app"),
        ],
        ..build
    };
    let line = run_line(&cmake, root, cfg!(windows));
    assert!(line.contains("/p/build/Debug/app"), "{line}");
}
