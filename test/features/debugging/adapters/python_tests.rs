use super::*;

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(String::from).collect()
}

fn plan(line: &str) -> Plan {
    parse(&words(line)).expect("plan")
}

#[test]
fn python_runs_a_script_with_its_arguments() {
    assert_eq!(
        plan("python -u -X dev app.py --port 80 -m x"),
        Plan {
            interpreter: None,
            program: Some("app.py".into()),
            module: None,
            python_args: words("-u -X dev"),
            args: words("--port 80 -m x"),
        }
    );
}

#[test]
fn python_runs_a_module() {
    let plan = plan("python3.12 -m http.server 8000 --bind ::1");
    assert_eq!(plan.module.as_deref(), Some("http.server"));
    assert_eq!(plan.program, None);
    assert_eq!(plan.args, words("8000 --bind ::1"));
}

#[test]
fn the_python_named_by_its_path_is_kept() {
    assert_eq!(
        plan(".venv/bin/python app.py").interpreter.as_deref(),
        Some(".venv/bin/python")
    );
    assert_eq!(
        plan(r"C:\Python\python.exe app.py").program.as_deref(),
        Some("app.py")
    );
    assert_eq!(plan("python.exe app.py").interpreter, None);
}

#[test]
fn the_launcher_of_windows_and_uv_run_python() {
    let py = plan("py -3.12 -u app.py");
    assert_eq!(
        (py.program.as_deref(), py.python_args),
        (Some("app.py"), words("-u"))
    );
    assert_eq!(plan("uv run app.py a").args, ["a"]);
    assert_eq!(
        plan("uv run python -m pkg.main").module.as_deref(),
        Some("pkg.main")
    );
    assert_eq!(plan("uv run -m pkg").module.as_deref(), Some("pkg"));
}

#[test]
fn a_command_of_python_without_a_script_is_refused() {
    for line in [
        "python",
        "python -c pass",
        "python -m",
        "python -V",
        "uv sync",
        "uv run --with x app.py",
        "py -3",
    ] {
        let error = parse(&words(line)).expect_err(line);
        assert!(error.contains("python -m module"), "{error}");
    }
}

#[test]
fn the_programs_of_python() {
    for name in ["python", "python3", "python3.12", "pypy3", "py", "uv"] {
        assert!(is_program(name), "{name}");
    }
    for name in ["pytest", "pythonw-tool", "pip"] {
        assert!(!is_program(name), "{name}");
    }
}

#[test]
fn the_launch_request_of_a_script() {
    let cwd = Path::new("/p");
    let request = launch(
        "app",
        &plan("python -u ./src/app.py --port 80"),
        cwd,
        Path::new("/p/.venv/bin/python"),
        json!({"A": "1"}),
    );
    assert_eq!(
        request,
        json!({
            "type": "debugpy",
            "request": "launch",
            "name": "app",
            "cwd": "/p",
            "program": text(&modules::normalize(&cwd.join("src/app.py"))),
            "args": ["--port", "80"],
            "env": {"A": "1"},
            "python": "/p/.venv/bin/python",
            "pythonArgs": ["-u"],
            "console": "internalConsole",
            "justMyCode": true,
        })
    );
}

#[test]
fn the_launch_request_of_a_module() {
    let request = launch(
        "server",
        &plan("python -m http.server 8000"),
        Path::new("/p"),
        Path::new("python"),
        json!({}),
    );
    assert_eq!(request["module"], "http.server");
    assert_eq!(request["args"], json!(["8000"]));
    assert_eq!(request.get("program"), None);
}
