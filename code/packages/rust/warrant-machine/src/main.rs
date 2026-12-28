//! The `warrant-machine` binary: the one place that touches the host. Everything else is in
//! the library, behind [`warrant_machine::cli::DocumentStore`].

mod host;

use std::io::Write;
use std::process::ExitCode;
use warrant_machine::cli::{run, DocumentStore, Outcome};

/// Run the command line. An argument that is not Unicode (`env::args` would panic on one)
/// names no command and no document: it is answered as an empty command line, with the usage
/// message and exit 2.
fn outcome<E>(args: impl Iterator<Item = Result<String, E>>, store: &dyn DocumentStore) -> Outcome {
    let args: Result<Vec<String>, E> = args.collect();
    run(&args.unwrap_or_default(), store)
}

fn main() -> ExitCode {
    let args = std::env::args_os().skip(1).map(|a| a.into_string());
    let outcome = outcome(args, &host::FsStore);
    // A closed pipe is not worth a panic: the exit status carries the verdict.
    let _ = std::io::stdout().write_all(outcome.out.as_bytes());
    let _ = std::io::stderr().write_all(outcome.err.as_bytes());
    ExitCode::from(outcome.code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_argument_that_is_not_unicode_is_a_usage_error() {
        let args = [Ok("gen".to_string()), Err(())];
        let got = outcome(args.into_iter(), &host::FsStore);
        assert_eq!(got.code, 2);
        assert!(got.err.contains("usage:"), "{}", got.err);
    }
}
