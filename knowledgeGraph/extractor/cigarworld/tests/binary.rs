//! The run of the binary is not wired yet. No request is made.

#![allow(clippy::unwrap_used)]

use std::process::Command;

#[test]
fn the_binary_fails_instead_of_pretending_to_extract() {
    let output = Command::new(env!("CARGO_BIN_EXE_extractor_cigarworld"))
        .output()
        .unwrap();

    assert!(!output.status.success());
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        "error: extractor_cigarworld cannot run an extraction yet: nothing was fetched or stored\n"
    );
}
