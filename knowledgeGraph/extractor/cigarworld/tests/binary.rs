//! The binary. Only arguments that end it before any request may be tested here: every call also
//! names a database that cannot be opened, so that it stops before the first request even if its
//! arguments were accepted by mistake.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

const NO_DATABASE: &str = "--dbPath=/dev/null/none.rl";

fn extractor(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_extractor_cigarworld"))
        .args(arguments)
        .arg(NO_DATABASE)
        .output()
        .unwrap()
}

fn error(arguments: &[&str]) -> String {
    let output = extractor(arguments);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    String::from_utf8(output.stderr).unwrap()
}

#[test]
fn prints_the_help() {
    let output = extractor(&["--help"]);

    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--config"), "{help}");
}

#[test]
fn fails_with_the_name_of_another_extractor() {
    let error = error(&["--kind=extractor", "--name=cigarfinder", "--gitSha=e19b57c"]);

    assert!(error.contains("`name` cigarworld"), "{error}");
}

#[test]
fn fails_without_the_version() {
    let error = error(&["--kind=extractor", "--name=cigarworld"]);

    assert!(error.contains("`gitSha` is required"), "{error}");
}

#[test]
fn fails_with_a_limit_of_0() {
    let error = error(&[
        "--kind=extractor",
        "--name=cigarworld",
        "--gitSha=e19b57c",
        r#"--config={"ccCigarLimit": 0}"#,
    ]);

    assert!(error.contains("`ccCigarLimit`"), "{error}");
}

/// Runs the binary in the directory `current`, with `temporary` for the temporary files.
fn error_in(current: &Path, temporary: &Path, arguments: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_extractor_cigarworld"))
        .args(["--kind=extractor", "--name=cigarworld", "--gitSha=e19b57c"])
        .args(arguments)
        .arg(NO_DATABASE)
        .current_dir(current)
        .env("TMPDIR", temporary)
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    String::from_utf8(output.stderr).unwrap()
}

/// `adapter_cli` reads a copy of the file without the limits.
#[test]
fn no_copy_of_the_file_of_config_path_is_left() {
    let current = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    for (json, expected) in [
        // stops at the database, i.e. after the arguments are accepted
        (r#"{"ccSeriesLimit": 1}"#, "cannot start the extraction"),
        (r#"{"ccSeriesLimit": 0}"#, "`ccSeriesLimit`"),
        (r#"{"ccSeriesLimit": 1, "unknown": 1}"#, "`unknown`"),
    ] {
        fs::write(current.path().join("config.json"), json).unwrap();

        let error = error_in(
            current.path(),
            temporary.path(),
            &["--configPath", "config.json"],
        );

        assert!(error.contains(expected), "{error}");
        assert_eq!(fs::read_dir(temporary.path()).unwrap().count(), 0);
    }
}

#[test]
fn only_a_file_with_the_limits_needs_a_copy() {
    let current = tempfile::tempdir().unwrap();
    let missing = current.path().join("missing");
    for (json, expected) in [
        (r#"{"runID": "a"}"#, "cannot start the extraction"),
        (
            r#"{"ccSeriesLimit": 1}"#,
            r#"`configPath` file "config.json" cannot be read"#,
        ),
    ] {
        fs::write(current.path().join("config.json"), json).unwrap();

        let error = error_in(current.path(), &missing, &["--configPath", "config.json"]);

        assert!(error.contains(expected), "{error}");
    }
}

/// The command line takes `-a.json` for an argument. Its copy must not be accepted instead.
#[test]
fn a_path_that_looks_like_an_argument_fails() {
    let current = tempfile::tempdir().unwrap();
    let temporary = tempfile::tempdir().unwrap();
    for name in ["-a.json", "--"] {
        fs::write(current.path().join(name), r#"{"ccSeriesLimit": 1}"#).unwrap();

        let error = error_in(current.path(), temporary.path(), &["--configPath", name]);

        assert!(error.starts_with("error: command line:"), "{error}");
    }
}
