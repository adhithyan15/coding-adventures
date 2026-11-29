//! Print the canonical ADL core PIF layer for fixture regeneration.

use std::env;
use std::fs;
use std::process::ExitCode;

fn main() -> ExitCode {
    let Some(path) = env::args_os().nth(1) else {
        eprintln!("usage: adl-prelude <preceding-pif-file>");
        return ExitCode::from(2);
    };
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) => {
            eprintln!("cannot read preceding PIF file: {error}");
            return ExitCode::from(2);
        }
    };
    print!("{}", adl_prelude::generate(&bytes));
    ExitCode::SUCCESS
}
