//! `hnl-flat-votes`: see the library documentation.

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (code, out, err) = hnl_flat_votes::cli::run(&args);
    for l in out {
        println!("{l}");
    }
    for l in err {
        eprintln!("{l}");
    }
    ExitCode::from(code)
}
