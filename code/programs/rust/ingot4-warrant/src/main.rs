//! The command line: see [`ingot4_warrant::cli`].

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut out = std::io::stdout().lock();
    match ingot4_warrant::cli::run(&args, &mut out) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ingot4-warrant: {e}");
            ExitCode::FAILURE
        }
    }
}
