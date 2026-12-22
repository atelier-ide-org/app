use super::*;

fn project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("atelier-cmake-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("CMakeLists.txt"), "project(app)").unwrap();
    dir
}

fn exe(name: &str) -> PathBuf {
    match cfg!(windows) {
        true => PathBuf::from(format!("{name}.exe")),
        false => PathBuf::from(name),
    }
}

#[test]
fn the_program_of_a_build_folder_or_ctest_is_run_with_coverage() {
    let dir = project();
    assert_eq!(cmake_project(&dir.join("src"), &dir), Some(dir.clone()));
    assert_eq!(
        target("cmake --build build && ./build/app --n 3", &dir, &dir),
        Some(Target::Program(exe("app"), vec!["--n".into(), "3".into()]))
    );
    assert_eq!(
        target("build/Debug/app.exe", &dir, &dir),
        Some(Target::Program(PathBuf::from("app.exe"), Vec::new()))
    );
    assert_eq!(
        target(
            "ctest --test-dir build -j 4 --output-on-failure",
            &dir,
            &dir
        ),
        Some(Target::Ctest(vec![
            "-j".into(),
            "4".into(),
            "--output-on-failure".into()
        ]))
    );
    assert_eq!(target("make", &dir, &dir), None);
    assert_eq!(target("./scripts/run.sh", &dir, &dir), None);
    let _ = std::fs::remove_dir_all(&dir);
}

fn files(report: &str) -> Files {
    Files {
        raw: "/t/raw".into(),
        profdata: "/t/p.profdata".into(),
        report: report.into(),
    }
}

#[test]
fn clang_builds_with_the_flags_of_its_coverage_then_llvm_cov_writes_lcov() {
    let tools = Tools {
        clang: true,
        gcovr: false,
        ninja: true,
    };
    let program = Target::Program(PathBuf::from("app"), vec!["x".into()]);
    let line = line(&program, Path::new("/p"), tools, &files("/t/r.info"), false).unwrap();
    for part in [
        " -G Ninja ",
        "'-DCMAKE_CXX_FLAGS=-fprofile-instr-generate -fcoverage-mapping'",
        "-DCMAKE_CXX_COMPILER=clang++",
        "LLVM_PROFILE_FILE='/t/raw/%p.profraw' ",
        "llvm-profdata merge -sparse -o /t/p.profdata /t/raw/*.profraw",
        "llvm-cov export -format=lcov -instr-profile=/t/p.profdata -object ",
        "> /t/r.info",
    ] {
        assert!(line.contains(part), "{part} in {line}");
    }
    let line = line_of_ctest(tools, true);
    for part in [
        "$env:LLVM_PROFILE_FILE='/t/raw\\%p.profraw'",
        "ctest --test-dir ",
        "Get-ChildItem",
        "| Out-File -Encoding utf8 /t/r.info",
    ] {
        assert!(line.contains(part), "{part} in {line}");
    }
}

fn line_of_ctest(tools: Tools, windows: bool) -> String {
    let ctest = Target::Ctest(Vec::new());
    line(&ctest, Path::new("/p"), tools, &files("/t/r.info"), windows).unwrap()
}

#[test]
fn gcc_builds_with_coverage_then_gcovr_writes_cobertura() {
    let tools = Tools {
        clang: false,
        gcovr: true,
        ninja: false,
    };
    let line = line(
        &Target::Ctest(Vec::new()),
        Path::new("/p"),
        tools,
        &files("/t/r.xml"),
        false,
    )
    .unwrap();
    assert!(line.contains("'-DCMAKE_C_FLAGS=--coverage'"), "{line}");
    assert!(
        line.contains("gcovr -r /p -d --cobertura /t/r.xml "),
        "{line}"
    );
    assert!(!line.contains("llvm") && !line.contains("Ninja"), "{line}");
    let none = Tools::default();
    assert!(line_none(none).is_none());
}

fn line_none(tools: Tools) -> Option<String> {
    line(
        &Target::Ctest(Vec::new()),
        Path::new("/p"),
        tools,
        &files("/t/r.xml"),
        false,
    )
}
