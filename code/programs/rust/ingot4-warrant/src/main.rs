//! The command line: see [`ingot4_warrant::cli`].

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut out = std::io::stdout().lock();
    let done = ingot4_warrant::cli::utf8(std::env::args_os().skip(1))
        .and_then(|args| ingot4_warrant::cli::run(&args, &mut out));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ingot4-warrant: {e}");
            ExitCode::FAILURE
        }
    }
}
