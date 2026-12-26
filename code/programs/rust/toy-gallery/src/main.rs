//! The composition root: bind the real host and run one command.

use std::process::ExitCode;

use toy_gallery::cli::{run, EXIT_UNUSABLE};
use toy_gallery::host::SystemHost;

fn main() -> ExitCode {
    // An argument that is not UTF-8 is a usage error, not a panic.
    let args: Result<Vec<String>, _> = std::env::args_os()
        .skip(1)
        .map(|argument| argument.into_string())
        .collect();
    match args {
        Ok(args) => ExitCode::from(run(&args, &SystemHost, &mut std::io::stdout())),
        Err(_) => ExitCode::from(EXIT_UNUSABLE),
    }
}
