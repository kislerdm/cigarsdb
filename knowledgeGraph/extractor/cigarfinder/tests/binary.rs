//! The binary. Only arguments that end it before any request may be tested here.

#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

fn extractor(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_extractor_cigarfinder"))
        .args(arguments)
        .output()
        .unwrap()
}

#[test]
fn prints_the_help() {
    let output = extractor(&["--help"]);

    assert!(output.status.success(), "{output:?}");
    let help = String::from_utf8(output.stdout).unwrap();
    assert!(help.contains("--ccLimit"), "{help}");
}

#[test]
fn fails_on_an_unknown_argument() {
    let output = extractor(&[
        "--kind=extractor",
        "--name=cigarfinder",
        "--gitSha=e19b57c",
        "--unknown",
    ]);

    assert!(!output.status.success(), "{output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("--unknown"), "{error}");
}

#[test]
fn fails_without_the_version() {
    let output = extractor(&["--kind=extractor", "--name=cigarfinder"]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("`gitSha` is required"), "{error}");
}
