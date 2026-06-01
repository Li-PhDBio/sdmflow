use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sdmflow"))
        .args(args)
        .output()
        .expect("sdmflow binary should run")
}

#[test]
fn help_lists_available_commands() {
    let output = run(&["--help"]);

    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    for expected in [
        "sdmflow", "doctor", "import", "status", "pause", "resume", "diagnose",
    ] {
        assert!(
            stdout.contains(expected),
            "help output should contain {expected:?}, got:\n{stdout}"
        );
    }
}

#[test]
fn available_commands_exit_successfully() {
    for command in ["doctor", "import", "status", "pause", "resume", "diagnose"] {
        let output = run(&[command]);

        assert!(
            output.status.success(),
            "{command:?} should succeed, stderr:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn unknown_command_exits_with_a_readable_error() {
    let output = run(&["not-a-command"]);

    assert!(!output.status.success());

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("SDMFLOW_UNKNOWN_COMMAND")
            && stderr.contains("unknown command")
            && stderr.contains("not-a-command"),
        "stderr should explain the unknown command, got:\n{stderr}"
    );
}
