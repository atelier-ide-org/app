use super::*;

fn words(line: &str) -> Vec<String> {
    line.split(' ').map(String::from).collect()
}

fn plan(line: &str) -> Plan {
    parse(&words(line)).expect("plan")
}

#[test]
fn node_runs_a_script_with_its_arguments() {
    assert_eq!(
        plan("node server.js --port 80 -- x"),
        Plan {
            program: Some("server.js".into()),
            runtime: None,
            runtime_args: vec![],
            args: words("--port 80 -- x"),
        }
    );
}

#[test]
fn the_options_of_node_stay_before_the_script() {
    let plan = plan(
        "node --enable-source-maps -r dotenv/config --inspect-brk=9229 --import tsx src/app.ts a",
    );
    assert_eq!(plan.program.as_deref(), Some("src/app.ts"));
    assert_eq!(
        plan.runtime_args,
        words("--enable-source-maps -r dotenv/config --import tsx")
    );
    assert_eq!(plan.args, ["a"]);
    let tests = self::plan("node --test");
    assert_eq!((tests.program, tests.runtime_args), (None, words("--test")));
}

#[test]
fn a_command_of_node_without_a_script_is_refused() {
    for line in ["node", "node -e 1", "node --print 1", "node --watch"] {
        let error = parse(&words(line)).expect_err(line);
        assert!(error.contains("node fichier.js"), "{error}");
    }
}

#[test]
fn a_package_manager_runs_the_script_of_the_package() {
    for (line, runtime, args) in [
        ("npm run dev -- --port 80", "npm", "run dev -- --port 80"),
        ("npm start", "npm", "start"),
        ("npm.cmd test", "npm", "test"),
        ("pnpm dev", "pnpm", "dev"),
        ("pnpm run dev", "pnpm", "run dev"),
        ("yarn dev --open", "yarn", "dev --open"),
        ("bun run dev", "bun", "run dev"),
        ("npx vite build", "npx", "vite build"),
    ] {
        assert_eq!(
            plan(line),
            Plan {
                program: None,
                runtime: Some(runtime.into()),
                runtime_args: words(args),
                args: vec![],
            },
            "{line}"
        );
    }
}

#[test]
fn what_a_package_manager_does_not_run_is_refused() {
    for line in [
        "npm install",
        "npm",
        "pnpm add left-pad",
        "yarn",
        "yarn --version",
        "bun x.ts",
        "bun run",
        "npx",
    ] {
        assert!(parse(&words(line)).is_err(), "{line}");
    }
}

#[test]
fn tsx_and_ts_node_become_options_of_node() {
    let tsx = plan("tsx src/app.ts a -b");
    assert_eq!(tsx.runtime, None);
    assert_eq!(tsx.program.as_deref(), Some("src/app.ts"));
    assert_eq!(tsx.runtime_args, words("--import tsx"));
    assert_eq!(tsx.args, words("a -b"));
    let ts_node = plan("ts-node src/app.ts");
    assert_eq!(ts_node.runtime_args, words("-r ts-node/register"));
    assert!(parse(&words("tsx watch src/app.ts")).is_err());
    assert!(parse(&words("tsx --tsconfig x.json src/app.ts")).is_err());
}

#[test]
fn how_a_typescript_file_is_run() {
    let args = |tsx, ts_node, version, extension| {
        typescript_args(tsx, ts_node, version, extension).map(|a| a.join(" "))
    };
    assert_eq!(
        args(true, true, (22, 0), "ts").as_deref(),
        Some("--import tsx")
    );
    assert_eq!(
        args(true, false, (18, 19), "tsx").as_deref(),
        Some("--import tsx")
    );
    assert_eq!(
        args(true, false, (20, 5), "ts").as_deref(),
        Some("--loader tsx")
    );
    assert_eq!(
        args(false, true, (16, 0), "ts").as_deref(),
        Some("-r ts-node/register")
    );
    assert_eq!(args(false, false, (26, 13), "mts").as_deref(), Some(""));
    assert_eq!(args(false, false, (22, 18), "ts").as_deref(), Some(""));
    assert_eq!(args(false, false, (23, 6), "ts").as_deref(), Some(""));
    assert_eq!(
        args(false, false, (22, 6), "ts").as_deref(),
        Some("--experimental-strip-types")
    );
    assert_eq!(
        args(false, false, (23, 0), "cts").as_deref(),
        Some("--experimental-strip-types")
    );
    assert_eq!(args(false, false, (22, 5), "ts"), None);
    assert_eq!(args(false, false, (20, 11), "ts"), None);
    assert_eq!(args(false, false, (26, 0), "tsx"), None);
}

#[test]
fn the_version_of_node() {
    assert_eq!(parse_version("v22.11.0\n"), (22, 11));
    assert_eq!(parse_version("nothing"), (0, 0));
}

#[test]
fn the_launch_request_of_a_script() {
    let (cwd, root, node) = (Path::new("/p/web"), Path::new("/p"), Path::new("/bin/node"));
    let request = launch(
        "server",
        &plan("tsx ./src/app.ts --port 80"),
        cwd,
        root,
        node,
        json!({"A": "1"}),
    );
    assert_eq!(
        request,
        json!({
            "type": "pwa-node",
            "request": "launch",
            "name": "server",
            "cwd": "/p/web",
            "__workspaceFolder": "/p",
            "program": text(&modules::normalize(&cwd.join("src/app.ts"))),
            "args": ["--port", "80"],
            "runtimeExecutable": "/bin/node",
            "runtimeArgs": ["--import", "tsx"],
            "env": {"A": "1"},
            "console": "integratedTerminal",
            "outputCapture": "std",
            "sourceMaps": true,
            "resolveSourceMapLocations": ["**", "!**/node_modules/**"],
            "outFiles": ["/p/**/*.(m|c|)js", "!**/node_modules/**"],
            "skipFiles": ["<node_internals>/**"],
        })
    );
}

#[test]
fn the_launch_request_of_a_package_manager() {
    let request = launch(
        "dev",
        &plan("npm run dev"),
        Path::new("/p"),
        Path::new("/p"),
        Path::new("/bin/node"),
        json!({}),
    );
    assert_eq!(request["runtimeExecutable"], "npm");
    assert_eq!(request["runtimeArgs"], json!(["run", "dev"]));
    assert_eq!(request.get("program"), None);
    assert_eq!(request["args"], json!([]));
}
