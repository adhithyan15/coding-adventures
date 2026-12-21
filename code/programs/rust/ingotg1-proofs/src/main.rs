//! `ingotg1-proofs`: the Ingot-G1 claims of the hardware-proof engine.
//!
//! ```text
//! ingotg1-proofs gen   [--receipt <path>]
//! ingotg1-proofs check [--receipt <path>]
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
    let code = ingotg1_proofs::cli::main_with(
        &args,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    );
    ExitCode::from(code)
}
