//! The write path: build a `gdctl set` command line and run it.

use crate::backend::BackendError;
use std::process::{Command, Stdio};

/// Where to find the tool. `$GDCTL_GUI_GDCTL` overrides it, so a development
/// checkout of mutter's script can be exercised without installing one.
pub fn gdctl_path() -> std::path::PathBuf {
    match std::env::var_os("GDCTL_GUI_GDCTL") {
        Some(path) => std::path::PathBuf::from(path),
        None => std::path::PathBuf::from("gdctl"),
    }
}

/// Run gdctl and turn its exit status into an outcome. The call blocks for the
/// length of one configuration change, which is what the user is waiting for
/// anyway; the UI shows a spinner while it runs.
pub fn run(argv: &[String]) -> Result<String, BackendError> {
    let program = gdctl_path();
    let args: &[String] = match argv.first().map(String::as_str) {
        // A draft produces the command line as the user sees it, program name
        // included; where the program lives is ours to decide.
        Some("gdctl") => &argv[1..],
        _ => argv,
    };
    let output = Command::new(&program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| {
            BackendError::NoGdctl(format!(
                "Could not run {} ({e}). Install the mutter package, which provides gdctl.",
                program.display()
            ))
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let mut message = String::from_utf8_lossy(&output.stderr).into_owned();
    if message.trim().is_empty() {
        message = String::from_utf8_lossy(&output.stdout).into_owned();
    }
    let message = clean(&message);
    Err(BackendError::Rejected(if message.is_empty() {
        format!("gdctl exited with {}", output.status)
    } else {
        message
    }))
}

/// gdctl prefixes compositor errors with the D-Bus error name and prints a usage
/// block for argument mistakes; keep the part worth reading.
fn clean(text: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("usage:") || line.starts_with("gdctl:") {
            continue;
        }
        lines.push(line);
    }
    lines.join(" ").trim().to_string()
}
