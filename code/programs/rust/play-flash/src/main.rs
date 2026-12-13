//! Thin binary entrypoint for `play-flash`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::io::{self, ErrorKind, Write};
use std::process::ExitCode;

use play_flash::{help_text, parse_cli_args_os, run_with_io, ShellError};

fn write_stdout_broken_pipe_safe(text: &str) -> ExitCode {
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    match handle
        .write_all(text.as_bytes())
        .and_then(|()| handle.flush())
    {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) if err.kind() == ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(io::stderr().lock(), "error: failed writing stdout: {err}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let config = match parse_cli_args_os(std::env::args_os().skip(1)) {
        Ok(cfg) => cfg,
        Err(err) => {
            let _ = writeln!(io::stderr().lock(), "error: {err}\n\n{}", help_text());
            return ExitCode::from(2);
        }
    };

    if config.help {
        return write_stdout_broken_pipe_safe(help_text());
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    match run_with_io(&config, &mut reader, &mut writer) {
        Ok(_) | Err(ShellError::BrokenPipe) => ExitCode::SUCCESS,
        Err(err) => {
            let _ = writeln!(io::stderr().lock(), "error: {err}");
            ExitCode::FAILURE
        }
    }
}
