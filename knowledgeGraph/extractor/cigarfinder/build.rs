//! Sets `GIT_SHA`, the value of `Fact.gitSha`, to the commit of the sources.

#![allow(clippy::print_stdout)] // cargo reads the instructions from stdout

use std::error::Error;
use std::process::Command;

fn main() -> Result<(), Box<dyn Error>> {
    // every commit, checkout and rebase appends to it; asked from git because `.git` of a
    // worktree is a file
    let reflog = git(&["rev-parse", "--git-path", "logs/HEAD"])?;
    println!("cargo::rerun-if-changed={reflog}");
    println!("cargo::rustc-env=GIT_SHA={}", git(&["rev-parse", "HEAD"])?);
    Ok(())
}

/// The output of the command of git. The build fails without it: the data must not be stored
/// without the version of the code that extracted them.
fn git(arguments: &[&str]) -> Result<String, Box<dyn Error>> {
    let output = Command::new("git").args(arguments).output()?;
    if !output.status.success() {
        return Err(format!(
            "`git {}` failed, the extractor is built from a git checkout: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}
