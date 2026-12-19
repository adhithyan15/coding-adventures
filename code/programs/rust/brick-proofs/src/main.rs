//! The `brick-proofs` binary: arguments in, exit code out.  All behaviour is in the library
//! ([`brick_proofs::cli::main_with`]), so every path is testable.

use std::io::Write;

fn main() -> std::process::ExitCode {
    let args: Vec<Option<String>> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string().ok())
        .collect();
    let stdout = std::io::stdout();
    let stderr = std::io::stderr();
    let (mut out, mut err) = (stdout.lock(), stderr.lock());
    let code = brick_proofs::cli::main_with(&args, &mut out, &mut err);
    let _ = out.flush();
    std::process::ExitCode::from(code)
}
