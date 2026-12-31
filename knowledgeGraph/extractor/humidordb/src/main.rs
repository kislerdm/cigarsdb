//! The extractor of the data from humidordb.com. Its run is not wired yet: it neither requests nor
//! stores anything, and it fails, so that it cannot be taken for an extraction.

use std::process::ExitCode;

fn main() -> ExitCode {
    eprintln!(
        "error: extractor_humidordb cannot run an extraction yet: nothing was fetched or stored"
    );
    ExitCode::FAILURE
}
