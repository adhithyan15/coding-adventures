//! The `warrant-machine` binary: the one place that touches the host. Everything else is in
//! the library, behind [`warrant_machine::cli::DocumentStore`].

mod host;

use std::io::Write;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let outcome = warrant_machine::cli::run(&args, &host::FsStore);
    // A closed pipe is not worth a panic: the exit status carries the verdict.
    let _ = std::io::stdout().write_all(outcome.out.as_bytes());
    let _ = std::io::stderr().write_all(outcome.err.as_bytes());
    ExitCode::from(outcome.code)
}
