//! End-to-end check against the compositor: the binary reads a live session and
//! the command line it generates is one the real `gdctl` accepts. Skipped when
//! there is no compositor to ask, so it stays out of headless builds.

use std::process::Command;

/// Runs the binary against the session. `None` means the program could not do
/// its job here: exit code 2 is no compositor, 3 is no gdctl. Any other
/// non-zero exit is a failure of this program, not of the environment.
fn run(args: &[&str]) -> Option<std::process::Output> {
    let output = Command::new(env!("CARGO_BIN_EXE_gdctl-gui"))
        .args(args)
        .output()
        .expect("the binary runs");
    if output.status.success() {
        return Some(output);
    }
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    if matches!(output.status.code(), Some(2) | Some(3)) {
        eprintln!("skipping, nothing to check against: {}", stderr.trim());
        return None;
    }
    panic!("gdctl-gui {args:?} failed: {stderr}");
}

#[test]
fn live_session_reads_verifies_and_prints() {
    let Some(current) = run(&["--print-current"]) else {
        return;
    };
    let current = String::from_utf8(current.stdout).unwrap();
    assert!(current.starts_with("Layout mode: "), "{current}");
    assert!(current.contains("Logical monitor #1:"), "{current}");

    let command = String::from_utf8(run(&["--print-command"]).unwrap().stdout).unwrap();
    assert!(command.starts_with("gdctl set -P -L "), "{command}");

    // Verify-only: the compositor parses our arguments and reports, nothing
    // changes. A session without gdctl installed skips this part, because there
    // is nothing to cross-check the arguments against.
    let _ = run(&["--verify"]);

    // One frame of the real window, which is the picture the documentation uses:
    // a broken draw path fails the build rather than an eye.
    let shot = std::env::temp_dir().join("gdctl-gui-live-shot.png");
    let _ = std::fs::remove_file(&shot);
    let _ = run(&["--screenshot", &shot.to_string_lossy()]);
    let bytes = std::fs::read(&shot).expect("the window was drawn to the file");
    assert!(bytes.starts_with(b"\x89PNG"), "{shot:?} holds no png");
}
