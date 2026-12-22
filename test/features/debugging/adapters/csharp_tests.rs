use super::*;

fn words(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_string).collect()
}

#[test]
fn dotnet_run_names_its_project_and_the_arguments_of_the_program() {
    assert_eq!(parse(&words("dotnet run")), Ok(Plan::default()));
    assert_eq!(
        parse(&words(
            "dotnet run --project src/App/App.csproj -c Debug -- a -b"
        )),
        Ok(Plan {
            project: Some("src/App/App.csproj".into()),
            args: vec!["a".into(), "-b".into()],
        })
    );
    assert_eq!(
        parse(&words("dotnet run --project=api -f net8.0")),
        Ok(Plan {
            project: Some("api".into()),
            args: Vec::new(),
        })
    );
    assert!(parse(&words("dotnet build")).is_err());
    assert!(parse(&words("dotnet test")).is_err());
    assert!(is_program("dotnet") && !is_program("dotnet.exe2"));
}

#[test]
fn the_assembly_of_a_project() {
    let project = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFrameworks>net8.0;net6.0</TargetFrameworks>
    <AssemblyName>Shop.Cli</AssemblyName>
  </PropertyGroup>
</Project>"#;
    assert_eq!(target_framework(project).as_deref(), Some("net8.0"));
    assert_eq!(assembly_name(project, "Shop"), "Shop.Cli");
    let plain = "<Project><PropertyGroup><TargetFramework> net9.0 </TargetFramework></PropertyGroup></Project>";
    assert_eq!(target_framework(plain).as_deref(), Some("net9.0"));
    assert_eq!(assembly_name(plain, "Shop"), "Shop");
    assert_eq!(
        assembly_name("<AssemblyName>$(X)</AssemblyName>", "Shop"),
        "Shop"
    );
    assert_eq!(target_framework("<Project/>"), None);

    let dir = std::env::temp_dir().join(format!("atelier-dotnet-{}", std::process::id()));
    let built = dir.join("bin").join("Debug").join("net8.0");
    std::fs::create_dir_all(&built).unwrap();
    let csproj = dir.join("Shop.csproj");
    std::fs::write(&csproj, project).unwrap();
    assert_eq!(assembly(&csproj), None);
    std::fs::write(built.join("Shop.Cli.dll"), "").unwrap();
    assert_eq!(assembly(&csproj), Some(built.join("Shop.Cli.dll")));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn netcoredbg_launches_the_assembly() {
    let arguments = launch(
        "Shop",
        Path::new("/p/bin/Debug/net8.0/Shop.dll"),
        &["a".into()],
        Path::new("/p"),
        json!({"X": "1"}),
    );
    assert_eq!(arguments["type"], "coreclr");
    assert_eq!(arguments["request"], "launch");
    assert_eq!(
        arguments["program"],
        text(Path::new("/p/bin/Debug/net8.0/Shop.dll"))
    );
    assert_eq!(arguments["args"], json!(["a"]));
    assert_eq!(arguments["env"]["X"], "1");
    assert_eq!(arguments["stopAtEntry"], false);
}

#[test]
fn the_errors_of_dotnet_build_are_kept() {
    let output = "  Determining projects to restore...\n  Program.cs(3,1): error CS1002: ; expected [/p/App.csproj]\n  Program.cs(3,1): error CS1002: ; expected [/p/App.csproj]\n";
    assert_eq!(
        build_errors(output),
        "Program.cs(3,1): error CS1002: ; expected [/p/App.csproj]"
    );
    assert_eq!(build_errors("a\n\nb\n"), "a\nb");
}

#[test]
fn the_host_of_the_tests_is_found_in_what_dotnet_test_writes() {
    assert_eq!(test_host("Process Id: 16112, Name: testhost"), Some(16112));
    assert_eq!(test_host("  Process Id: 42, Name: testhost.x86"), Some(42));
    assert_eq!(test_host("ID de processus : 7, Nom : testhost"), Some(7));
    assert_eq!(
        test_host(
            "Host debugging is enabled. Please attach debugger to testhost process to continue."
        ),
        None
    );
    assert_eq!(test_host("Process Id: 99, Name: dotnet"), None);
}

#[test]
fn netcoredbg_attaches_to_the_host_of_the_tests() {
    let arguments = attach("CartTests", 42);
    assert_eq!(arguments["type"], "coreclr");
    assert_eq!(arguments["request"], "attach");
    assert_eq!(arguments["processId"], 42);
    assert_eq!(TEST_HOST_ENV[0], ("VSTEST_HOST_DEBUG", "1"));
    assert!(is_test(&words("dotnet test Shop.Tests")));
    assert!(!is_test(&words("dotnet run")));
}

#[test]
fn dotnet_test_debugged_writes_each_test_and_runs_one_framework() {
    let args = words("test Shop.Tests/Shop.Tests.csproj");
    assert_eq!(
        test_args(&args, Some("net8.0; net6.0")),
        words(
            "test Shop.Tests/Shop.Tests.csproj --logger console;verbosity=normal --framework net8.0"
        )
    );
    assert_eq!(
        test_args(&words("test -f net6.0"), Some("net8.0;net6.0")),
        words("test -f net6.0 --logger console;verbosity=normal")
    );
    assert_eq!(
        test_args(&words("test"), None),
        words("test --logger console;verbosity=normal")
    );
}
