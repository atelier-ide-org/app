use super::*;

fn words(line: &Line) -> Vec<&str> {
    line.words.iter().map(String::as_str).collect()
}

#[test]
fn quotes_keep_spaces_in_a_posix_command() {
    let line = parse_as(
        r#"cargo run --bin "my app" -- 'a b' c\ d "say \"hi\"" """#,
        false,
    )
    .expect("line");
    assert_eq!(
        words(&line),
        [
            "cargo",
            "run",
            "--bin",
            "my app",
            "--",
            "a b",
            "c d",
            "say \"hi\"",
            ""
        ]
    );
    assert_eq!(line.dir, None);
}

#[test]
fn the_backslashes_of_a_windows_path_stay() {
    let line = parse_as(r"node C:\dir\x.js \\server\share", false).expect("line");
    assert_eq!(words(&line), ["node", r"C:\dir\x.js", r"\\server\share"]);
    let line = parse_as(r#"node "C:\my dir\x.js""#, true).expect("line");
    assert_eq!(words(&line), ["node", r"C:\my dir\x.js"]);
}

#[test]
fn a_command_written_by_the_ide_for_powershell() {
    let line = parse_as("& 'cargo' 'run' '--bin' 'it''s' \"a`\"b\"", true).expect("line");
    assert_eq!(words(&line), ["cargo", "run", "--bin", "it's", "a\"b"]);
}

#[test]
fn a_change_of_folder_comes_first() {
    let line = parse_as(
        r"Set-Location -LiteralPath 'C:\p\web'; & 'npm' 'start'",
        true,
    )
    .expect("line");
    assert_eq!(line.dir.as_deref(), Some(r"C:\p\web"));
    assert_eq!(words(&line), ["npm", "start"]);
    let line = parse_as("cd '/p/it'\\''s' && 'npm' 'start'", false).expect("line");
    assert_eq!(line.dir.as_deref(), Some("/p/it's"));
    assert_eq!(words(&line), ["npm", "start"]);
}

#[test]
fn variables_before_the_program() {
    let line = parse_as(r#"RUST_LOG=debug NAME="a b" cargo run X=1"#, false).expect("line");
    assert_eq!(
        line.env,
        [
            ("RUST_LOG".to_string(), "debug".to_string()),
            ("NAME".to_string(), "a b".to_string())
        ]
    );
    assert_eq!(words(&line), ["cargo", "run", "X=1"]);
    assert_eq!(line.program(), "cargo");
}

#[test]
fn a_shell_operator_is_refused_unless_quoted() {
    let error = parse_as("cargo build && cargo run", false).expect_err("two commands");
    assert!(error.contains("« && »"), "{error}");
    assert!(parse_as("node x.js | tee log", false).is_err());
    assert!(parse_as("node x.js > log", false).is_err());
    assert!(parse_as("$env:A='1'; node x.js", true).is_err());
    let line = parse_as(r#"node x.js "&&" 'a;b'"#, false).expect("line");
    assert_eq!(words(&line), ["node", "x.js", "&&", "a;b"]);
}

#[test]
fn an_open_quote_is_an_error() {
    let error = parse_as("node \"x.js", false).expect_err("open quote");
    assert_eq!(error, tr!("debugging.adapters.open_quote"));
    assert!(parse_as("node 'x.js", true).is_err());
}

#[test]
fn the_name_of_a_program() {
    assert_eq!(name(r"C:\tools\Node.EXE"), "node");
    assert_eq!(name("/usr/bin/python3.12"), "python3.12");
    assert_eq!(name("npm.cmd"), "npm");
}

#[test]
fn the_separator_splits_the_words() {
    let all: Vec<String> = ["run", "--", "a", "--", "b"].map(String::from).to_vec();
    let (before, after) = split_at_separator(&all);
    assert_eq!(before, ["run"]);
    assert_eq!(after, ["a", "--", "b"]);
    let (before, after) = split_at_separator(&all[..1]);
    assert_eq!((before.len(), after.len()), (1, 0));
}
