use super::*;

fn root() -> PathBuf {
    std::env::temp_dir().join("atelier-debug-project")
}

fn config(command: &str) -> Target {
    Target {
        root: root(),
        config: Some(Config {
            name: "demo".into(),
            command: command.into(),
            dir: String::new(),
        }),
        file: Some(root().join("notes.txt")),
        line: None,
    }
}

fn file(name: &str) -> Target {
    Target {
        root: root(),
        config: None,
        file: Some(root().join(name)),
        line: Some(0),
    }
}

fn error(target: &Target) -> String {
    prepare(target, &|_| panic!("nothing is started")).expect_err("no adapter")
}

#[test]
fn the_configurations_that_can_be_debugged() {
    for command in [
        "cargo run",
        "cargo run --bin demo -- --port 80",
        "cargo test --lib adds",
        "RUST_LOG=debug cargo run",
        "& 'cargo' 'run' '--example' 'hello'",
        "cd 'web' && 'npm' 'start'",
        "Set-Location -LiteralPath 'web'; & 'npm' 'run' 'dev'",
        "node server.js",
        "npm run dev",
        "pnpm dev",
        "yarn dev",
        "bun run dev",
        "tsx src/app.ts",
        "python app.py",
        "python3 -m http.server",
        "uv run app.py",
        "dotnet run",
        "dotnet run --project src/App/App.csproj -- a",
    ] {
        let powershell = command.starts_with('&') || command.starts_with("Set-");
        if powershell == cfg!(windows) || !command.contains('\'') {
            assert!(supports(&config(command)), "{command}");
        }
    }
}

#[test]
fn the_configurations_that_cannot() {
    for command in [
        "",
        "cargo build",
        "cargo fmt",
        "npm install",
        "node -e 1",
        "python -c pass",
        "docker compose up",
        "cargo build && cargo run",
        "cargo run \"",
        "dotnet build",
        "dotnet test",
    ] {
        assert!(!supports(&config(command)), "{command}");
    }
}

#[test]
fn the_files_that_can_be_debugged() {
    for name in [
        "src/main.rs",
        "app.js",
        "app.mjs",
        "app.cjs",
        "app.ts",
        "app.MTS",
        "app.py",
        "main.c",
        "src/app.cpp",
        "Program.cs",
        "Main.kt",
    ] {
        assert!(supports(&file(name)), "{name}");
    }
    for name in ["notes.txt", "style.css", "Makefile", "app.h"] {
        assert!(!supports(&file(name)), "{name}");
    }
    let nothing = Target {
        file: None,
        ..file("x")
    };
    assert!(!supports(&nothing));
}

#[test]
fn the_title_is_the_configuration_or_the_file() {
    assert_eq!(title(&config("cargo run")), "demo");
    assert_eq!(title(&file("src/main.rs")), "main.rs");
}

#[test]
fn a_configuration_that_is_not_understood_names_what_is() {
    let message = error(&config("docker compose up"));
    assert!(message.contains("« docker compose up »"), "{message}");
    for known in ["cargo run", "cargo test", "npm run", "python -m module"] {
        assert!(message.contains(known), "{message}");
    }
    assert!(error(&config("cargo fmt")).contains("cargo fmt"));
    assert!(error(&config("npm install")).contains("npm install"));
    assert_eq!(
        error(&config("node \"x")),
        tr!("debugging.adapters.open_quote")
    );
    assert!(error(&config("cargo build; cargo run")).contains("« ; »"));
}

#[test]
fn a_file_that_cannot_be_debugged_says_so() {
    assert!(error(&file("notes.txt")).contains("notes.txt"));
    let nothing = Target {
        file: None,
        ..file("x")
    };
    assert_eq!(error(&nothing), tr!("debugging.adapters.nothing"));
}

#[test]
fn a_project_of_wsl_is_refused() {
    let target = Target {
        root: PathBuf::from(r"\\wsl.localhost\Ubuntu\home\me\app"),
        ..config("cargo run")
    };
    assert_eq!(error(&target), tr!("debugging.adapters.wsl"));
}

#[test]
fn the_folder_of_a_configuration() {
    assert_eq!(folder(&root(), ""), root());
    assert_eq!(folder(&root(), " /web/ "), root().join("web"));
}

#[test]
fn only_codelldb_on_windows_writes_the_output_of_the_program_on_its_own() {
    let adapter = |id| Adapter {
        id,
        program: None,
        args: Vec::new(),
        cwd: root(),
        env: Vec::new(),
        connection: Connection::Stdio,
        attach: false,
        arguments: Value::Null,
        companion: None,
    };
    assert_eq!(output_on_stdio(&adapter("codelldb")), cfg!(windows));
    assert!(!output_on_stdio(&adapter("pwa-node")));
    assert!(!output_on_stdio(&adapter("debugpy")));
}

#[test]
fn a_free_port_is_given() {
    assert_ne!(free_port().expect("port"), 0);
}

#[test]
fn only_the_kotlin_breakpoints_of_java_debug_are_given_as_other_files() {
    let rust = Path::new("/p/src/main.rs");
    assert_eq!(
        breakpoint_sources("codelldb", rust, &[1, 5]),
        vec![(rust.to_path_buf(), vec![0, 1])]
    );
    let missing = Path::new("/p/nowhere/App.kt");
    assert_eq!(
        breakpoint_sources("java", missing, &[2]),
        vec![(missing.to_path_buf(), vec![0])]
    );
}
