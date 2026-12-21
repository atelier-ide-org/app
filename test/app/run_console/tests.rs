use super::*;
use std::time::{Duration, Instant};

#[test]
fn a_run_ends_as_its_exit_code_says_unless_it_was_stopped() {
    assert_eq!(RunState::finished(false, 0, None), RunState::Succeeded);
    assert_eq!(RunState::finished(false, 2, None), RunState::Failed(2));
    assert_eq!(
        RunState::finished(false, -1073741510, None),
        RunState::Failed(-1073741510)
    );
    assert_eq!(
        RunState::finished(false, 1, Some("Killed")),
        RunState::Failed(1),
        "a signal is a failure"
    );
    assert_eq!(RunState::finished(true, 0, None), RunState::Stopped);
    assert_eq!(RunState::finished(true, 130, None), RunState::Stopped);
}

#[test]
fn the_states_use_the_icons_of_the_tests() {
    assert_eq!(RunState::Running.icon(), None, "a spinner");
    assert_eq!(RunState::Running.static_icon(), "run");
    assert_eq!(RunState::Succeeded.icon(), Some("success"));
    assert_eq!(RunState::Failed(1).icon(), Some("error"));
    assert_eq!(RunState::Stopped.icon(), Some("warning"));
}

#[test]
fn the_console_ends_with_the_exit_code_on_a_line_of_its_own() {
    let message = finished_message(3, None);
    assert!(message.contains('3'), "{message}");
    assert!(finished_message(1, Some("Killed")).contains("Killed"));
    assert_eq!(finished_text("end", 0), "\r\n\x1b[0mend\r\n");
    assert_eq!(finished_text("end", 7), "\r\n\r\n\x1b[0mend\r\n");
    let mut parser = vt100::Parser::new(crate::terminal::cells(10), crate::terminal::cells(60), 0);
    parser.process(b"compiling");
    parser.process(finished_text("Process finished with exit code 0", 9).as_bytes());
    assert_eq!(
        parser.screen().contents(),
        "compiling\n\nProcess finished with exit code 0"
    );
}

#[test]
fn exit_codes_are_signed_on_windows() {
    let status = portable_pty::ExitStatus::with_exit_code(0xC000_013A);
    let code = exit_code(&status);
    if cfg!(windows) {
        assert_eq!(code, -1073741510);
    } else {
        assert_eq!(code, 0xC000_013A);
    }
    assert_eq!(
        exit_code(&portable_pty::ExitStatus::with_exit_code(101)),
        101
    );
}

#[test]
fn powershell_ends_with_the_status_of_the_command() {
    let script = powershell_script("cargo run");
    let lines: Vec<&str> = script.lines().collect();
    assert_eq!(lines[1], "cargo run", "the command on a line of its own");
    assert!(script.contains("exit $LASTEXITCODE"));
    // UTF-16 little endian, in base 64.
    assert_eq!(encode_powershell("ab"), "YQBiAA==");
}

#[test]
fn the_shell_of_a_run_is_given_the_command() {
    let powershell = Shell {
        name: "PowerShell".into(),
        program: "powershell.exe".into(),
        args: vec!["-NoLogo".into(), "-NoExit".into()],
    };
    let run = run_shell(&powershell, "npm run \"dev\"");
    assert_eq!(run.program, "powershell.exe");
    assert_eq!(run.args[..2], ["-NoLogo", "-EncodedCommand"]);
    assert!(
        !run.args.contains(&"-NoExit".to_string()),
        "it ends with the run"
    );
    assert_eq!(
        run.args[2],
        encode_powershell(&powershell_script("npm run \"dev\""))
    );

    let pwsh = Shell {
        program: r"C:\Program Files\PowerShell\7\pwsh.EXE".into(),
        ..powershell.clone()
    };
    assert_eq!(run_shell(&pwsh, "x").args[1], "-EncodedCommand");

    let bash = Shell {
        name: "bash".into(),
        program: "/bin/bash".into(),
        args: Vec::new(),
    };
    assert_eq!(run_shell(&bash, "cargo test").args, ["-ic", "cargo test"]);

    let wsl = Shell::wsl("Ubuntu");
    let args = run_shell(&wsl, "make 'all'").args;
    assert_eq!(args[..4], ["-d", "Ubuntu", "-e", "sh"]);
    assert_eq!(args.last().map(String::as_str), Some("make 'all'"));
}

/// Runs `command` as a run configuration does and returns its exit code.
fn run(command: &str) -> (i64, String) {
    let root = std::env::current_dir().unwrap();
    let shell = run_shell(&Shell::default_shell(), command);
    let mut terminal = Terminal::start(&root, &shell, &[]).expect("A native shell is required");
    // PowerShell can take a while to start when the machine is busy.
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        terminal.poll();
        if let Some(status) = terminal.exit_status() {
            return (exit_code(status), terminal.screen());
        }
        assert!(Instant::now() < deadline, "The run did not end");
        std::thread::sleep(Duration::from_millis(25));
    }
}

#[test]
fn a_real_run_gives_the_exit_code_of_its_program() {
    // A program of its own, which PowerShell alone would report as 1.
    let failing = if cfg!(windows) {
        "cmd /c exit 7"
    } else {
        "sh -c 'exit 7'"
    };
    assert_eq!(run(failing).0, 7);
    let (code, screen) = run("echo ATELIER_RUN_OK");
    assert_eq!(code, 0, "{screen}");
    assert!(screen.contains("ATELIER_RUN_OK"), "{screen}");
    if cfg!(windows) {
        // A command of PowerShell that fails, without a program of its own.
        assert_eq!(run("Get-Item -LiteralPath 'Z:\\atelier\\none'").0, 1);
    }
}
