//! `ingot4-proofs`: the Ingot-4 block claims of the hardware-proof engine.
//!
//! ```text
//! ingot4-proofs gen   [--receipt <path>]
//! ingot4-proofs check [--receipt <path>]
//! ```
//!
//! Exit 0: every gate passed. Exit 1: a finding. Exit 2: bad arguments (a non-UTF-8 argument
//! included) or file trouble, or standard output could not be written.

use std::process::ExitCode;

fn main() -> ExitCode {
    // `into_string` fails (instead of panicking) on an argument that is not UTF-8.
    let args: Vec<Option<String>> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string().ok())
        .collect();
    let code = ingot4_proofs::cli::main_with(
        &args,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    );
    ExitCode::from(code)
}
