use super::*;

#[test]
fn node_writes_its_cpu_profiles_in_a_folder_of_the_project() {
    let root = Path::new("/p");
    let (line, output) = command_line("node server.js --port 3000", root, root).unwrap();
    let Output::CpuProfiles(dir) = output else {
        panic!("{output:?}");
    };
    assert!(line.starts_with("node --cpu-prof --cpu-prof-dir="));
    assert!(line.ends_with(" server.js --port 3000"));
    assert!(line.contains(&*dir.to_string_lossy()) || line.contains('\''));
    let (again, _) = command_line("node server.js --port 3000", root, root).unwrap();
    assert_eq!(line, again, "the same command each time");
}

#[test]
fn npm_passes_the_options_to_node_through_the_environment() {
    let (line, output) = command_line("npm run start", Path::new("/p"), Path::new("/p")).unwrap();
    assert!(matches!(output, Output::CpuProfiles(_)));
    assert!(line.contains("NODE_OPTIONS"));
    assert!(line.contains("npm run start"));
}

#[test]
fn an_unknown_command_is_refused() {
    assert!(command_line("make", Path::new("/p"), Path::new("/p")).is_err());
    assert!(command_line("  ", Path::new("/p"), Path::new("/p")).is_err());
}

#[test]
fn the_largest_cpu_profile_is_the_program() {
    let dir = std::env::temp_dir().join(format!("atelier-cpuprofiles-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.cpuprofile"), "{}").unwrap();
    std::fs::write(dir.join("b.cpuprofile"), "{\"nodes\": []}").unwrap();
    std::fs::write(dir.join("c.txt"), "a longer file that is not a profile").unwrap();
    assert_eq!(largest_profile(&dir), Some(dir.join("b.cpuprofile")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_symbols_of_samply_are_written_next_to_its_profile() {
    assert_eq!(
        symbols_file(Path::new("/t/profile.json.gz")),
        PathBuf::from("/t/profile.json.syms.json")
    );
    assert_eq!(
        browser_command(Path::new("/t/profile.json.gz")),
        "samply load /t/profile.json.gz"
    );
    assert_eq!(
        browser_command(Path::new("/t/my profile.json.gz")),
        "samply load '/t/my profile.json.gz'"
    );
}

#[test]
fn go_test_writes_its_cpu_profile_then_pprof_writes_it_as_text() {
    let root = Path::new("/p");
    let (line, output) = command_line("go test -run TestA ./calc", root, root).unwrap();
    let Output::File(text) = output else {
        panic!("{output:?}");
    };
    assert!(line.starts_with("go test -cpuprofile "), "{line}");
    assert!(
        line.contains(" -run TestA ./calc; go tool pprof -raw -output "),
        "{line}"
    );
    assert!(line.contains(&*text.to_string_lossy()), "{line}");
    assert_eq!(
        go_test(
            &["-run".into(), "^TestA$".into()],
            Path::new("/t/p"),
            Path::new("/t/b"),
            Path::new("/t/x.txt")
        ),
        // `$` is quoted, which PowerShell would read as a variable.
        "go test -cpuprofile /t/p -o /t/b -run '^TestA$'; go tool pprof -raw -output /t/x.txt /t/b /t/p"
    );
}

#[test]
fn the_last_command_of_a_line_is_profiled_after_the_others() {
    let root = Path::new("/p");
    let (line, output) = command_line("npm run build && node dist/a.js", root, root).unwrap();
    assert!(matches!(output, Output::CpuProfiles(_)));
    assert!(
        line.starts_with("npm run build && node --cpu-prof --cpu-prof-dir="),
        "{line}"
    );
    assert!(line.ends_with(" dist/a.js"), "{line}");
}

#[test]
fn gradle_run_is_refused_with_what_to_do() {
    let root = Path::new("/p");
    let error = command_line("gradle run", root, root).unwrap_err();
    assert!(error.contains("java"), "{error}");
}

#[test]
fn the_program_of_dotnet_run_is_the_library_of_its_project() {
    let dir = std::env::temp_dir().join(format!("atelier-dotnet-run-{}", std::process::id()));
    let app = dir.join("src").join("App");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::write(
        app.join("App.csproj"),
        "<Project><PropertyGroup><TargetFrameworks>net8.0;net9.0</TargetFrameworks>\
         <AssemblyName>acme</AssemblyName></PropertyGroup></Project>",
    )
    .unwrap();
    let words: Vec<String> = ["--project", "src/App", "-c", "Release", "--", "--port", "1"]
        .iter()
        .map(|w| w.to_string())
        .collect();
    let program = dotnet_program(&words, &dir).unwrap();
    assert_eq!(program.project, app.join("App.csproj"));
    assert_eq!(program.framework, "net8.0");
    assert_eq!(
        program.library,
        app.join("bin")
            .join("Release")
            .join("net8.0")
            .join("acme.dll")
    );
    assert_eq!(program.args, ["--port", "1"]);
    let line = dotnet_trace(&program, Path::new("/t/trace.nettrace"));
    assert!(
        line.contains("; dotnet-trace collect --format speedscope -o /t/trace.nettrace -- dotnet "),
        "{line}"
    );
    assert!(line.ends_with("acme.dll --port 1"), "{line}");
    assert!(dotnet_program(&[], &dir).is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn java_records_with_flight_recorder_then_jfr_prints_the_samples() {
    let line = java_flight(
        "java",
        "-jar app.jar",
        Path::new("/t/r.jfr"),
        Path::new("/t/r.json"),
        Path::new("/jdk/bin/jfr"),
        false,
    );
    assert_eq!(
        line,
        "java '-XX:StartFlightRecording=filename=/t/r.jfr,settings=profile' -jar app.jar; \
         /jdk/bin/jfr print --events jdk.ExecutionSample --json /t/r.jfr > /t/r.json"
    );
    let line = java_flight(
        "java",
        "Main",
        Path::new("/t/r.jfr"),
        Path::new("/t/r.json"),
        Path::new("/jdk/bin/jfr"),
        true,
    );
    assert!(line.ends_with("& /jdk/bin/jfr print --events jdk.ExecutionSample --json /t/r.jfr | Out-File -Encoding utf8 /t/r.json"), "{line}");
}
