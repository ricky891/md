//! End-to-end tests of the command-line interface (no window is opened).

use std::process::{Command, Output};

fn md(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_md"))
        .args(args)
        .output()
        .expect("failed to run md")
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn version_matches_cargo() {
    let out = md(&["--version"]);
    assert!(out.status.success());
    assert_eq!(
        stdout(&out).trim(),
        format!("md {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn help_explains_usage() {
    let out = md(&["--help"]);
    assert!(out.status.success());
    let help = stdout(&out);
    assert!(help.contains("Usage: md [FILE]"), "{help}");
    assert!(help.contains("created on first save"), "{help}");
}

#[test]
fn unreadable_path_fails_cleanly() {
    // A directory can't be opened as a document: expect a message, not a panic.
    let dir = env!("CARGO_MANIFEST_DIR");
    let out = md(&[dir]);
    assert_eq!(out.status.code(), Some(1));
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.starts_with("md: cannot open"), "{err}");
}

#[test]
fn unknown_flag_is_rejected() {
    let out = md(&["--definitely-not-a-flag"]);
    assert!(!out.status.success());
}
