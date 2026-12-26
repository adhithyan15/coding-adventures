//! `ingot4-abc-votes gen|record|check`; see the library documentation.

#![forbid(unsafe_code)]

use ingot4_abc_votes::cli::run;
use ingot4_abc_votes::Failed;

fn main() -> Result<(), Failed> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for l in run(&args)? {
        println!("{l}");
    }
    Ok(())
}
