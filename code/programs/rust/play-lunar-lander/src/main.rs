//! Binary entrypoint for `play-lunar-lander`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

use std::io;
use std::process::ExitCode;

use play_lunar_lander::{help_text, parse_cli_args, run_session, RunMode};

fn main() -> ExitCode {
    let config = match parse_cli_args(std::env::args().skip(1)) {
        Ok(cfg) => cfg,
        Err(err) => {
            eprintln!("error: {err}\n\n{}", help_text());
            return ExitCode::from(2);
        }
    };

    if config.mode == RunMode::Help {
        print!("{}", help_text());
        return ExitCode::SUCCESS;
    }

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();

    match run_session(&config, &mut reader, &mut writer) {
        Ok(_) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
