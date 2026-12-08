//! `ingot4-proofs`: the Ingot-4 block claims of the hardware-proof engine.
//!
//! ```text
//! ingot4-proofs gen   [--receipt <path>]
//! ingot4-proofs check [--receipt <path>]
//! ```
//!
//! Exit 0: every gate passed. Exit 1: a finding. Exit 2: bad arguments or file trouble.

use std::process::ExitCode;

use ingot4_proofs::cli;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(cmd) = cli::parse(&args) else {
        eprintln!("usage: ingot4-proofs <gen|check> [--receipt <path>]");
        return ExitCode::from(2);
    };
    let (code, out, err) = cli::run(&cmd);
    for l in out {
        println!("{l}");
    }
    for l in err {
        eprintln!("{l}");
    }
    ExitCode::from(code)
}
