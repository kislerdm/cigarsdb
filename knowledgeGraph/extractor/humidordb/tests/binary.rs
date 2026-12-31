//! The binary. It is not wired yet, so that it must not look like an extraction that succeeded.

#![allow(clippy::unwrap_used)]

use std::process::Command;

#[test]
fn fails_and_says_that_nothing_was_done() {
    let output = Command::new(env!("CARGO_BIN_EXE_extractor_humidordb"))
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(error.contains("nothing was fetched or stored"), "{error}");
}
