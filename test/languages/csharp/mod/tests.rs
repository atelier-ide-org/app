use super::*;

#[test]
fn a_project_runs_from_the_root() {
    let root = Path::new("/work");
    let (name, args) = run_arguments(Path::new("/work/src/App/App.csproj"), root);
    assert_eq!(name, "dotnet run App");
    assert_eq!(args, ["run", "--project", "src/App/App.csproj"]);
}

#[test]
fn the_project_of_a_file_is_the_nearest_one() {
    let root = std::env::temp_dir().join(format!("atelier-csharp-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let app = root.join("src").join("App");
    std::fs::create_dir_all(app.join("Models")).expect("folders");
    std::fs::write(
        app.join("App.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><OutputType>Exe</OutputType></PropertyGroup></Project>",
    )
    .expect("project");
    let tests = root.join("tests");
    std::fs::create_dir_all(&tests).expect("folder");
    std::fs::write(
        tests.join("Tests.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><IsTestProject>true</IsTestProject></PropertyGroup></Project>",
    )
    .expect("project");
    let file = app.join("Models").join("User.cs");
    assert_eq!(project_of(&file, &root), Some(app.join("App.csproj")));
    let found = projects(&root);
    assert_eq!(found, [app.join("App.csproj"), tests.join("Tests.csproj")]);
    assert!(runnable(&found[0]));
    assert!(!runnable(&found[1]));
    let _ = std::fs::remove_dir_all(&root);
}
