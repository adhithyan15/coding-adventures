//! `ingotg1-verilog-votes gen|record|check|list`; see the library documentation.  All the work,
//! argument parsing included, is `ingotg1_verilog_votes::run`, so the tests reach it.

#![forbid(unsafe_code)]

use ingotg1_verilog_votes::{run, Failed};

fn main() -> Result<(), Failed> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for line in run(&args)? {
        println!("{line}");
    }
    Ok(())
}
