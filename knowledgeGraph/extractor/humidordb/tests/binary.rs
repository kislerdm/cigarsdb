//! The binary. Only arguments that end it before any request may be tested here.

#![allow(clippy::unwrap_used)]

use std::process::{Command, Output};

fn extractor(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_extractor_humidordb"))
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
fn fails_with_the_name_of_another_extractor() {
    let output = extractor(&["--kind=extractor", "--name=cigarfinder", "--gitSha=e19b57c"]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("`name` humidordb"), "{error}");
}

#[test]
fn fails_without_the_version() {
    let output = extractor(&["--kind=extractor", "--name=humidordb"]);

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("`gitSha` is required"), "{error}");
}
