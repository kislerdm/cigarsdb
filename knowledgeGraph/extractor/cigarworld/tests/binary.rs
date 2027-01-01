//! The binary. Only arguments that end it before any request may be tested here: every call also
//! names a database that cannot be opened, so that it stops before the first request even if its
//! arguments were accepted by mistake.

#![allow(clippy::unwrap_used)]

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
