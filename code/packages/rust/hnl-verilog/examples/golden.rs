//! # `golden`: regenerate or check the committed Verilog of the Ingot-4 tops
//!
//! ```text
//!   cargo run -p hnl-verilog --example golden -- gen     # rewrite golden/*.v
//!   cargo run -p hnl-verilog --example golden -- check   # fail on any byte of difference
//! ```
//!
//! The files `golden/ingot4_top_w8.v` and `golden/ingot4_top_w12.v` are the
//! output of [`hnl_verilog::write_verilog`] for the two Ingot-4 tops,
//! converted to HNLF by the normative `hnl_flat::from_netlist`. They are
//! committed so a change to the writer, to the converter or to the CPU netlist
//! shows up as a reviewable diff of the Verilog that goes to fabrication.
//!
//! `check` is what `BUILD` runs; `tests/golden.rs` does the same comparison
//! against the files embedded at compile time, so `cargo test` alone catches
//! a stale file. Only this example touches the file system.

use std::path::PathBuf;
use std::process::ExitCode;

/// `(file name, width)` of every golden file.
const FILES: [(&str, usize); 2] = [("ingot4_top_w8.v", 8), ("ingot4_top_w12.v", 12)];

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("golden")
}

fn render(width: usize) -> Result<String, String> {
    let netlist = ingot4_netlist::build_top(width).map_err(|e| format!("build_top: {e:?}"))?;
    let flat = hnl_flat::from_netlist(&netlist).map_err(|e| format!("from_netlist: {e}"))?;
    hnl_verilog::write_verilog(&flat).map_err(|e| format!("write_verilog: {e}"))
}

fn main() -> ExitCode {
    let cmd = std::env::args().nth(1).unwrap_or_default();
    if cmd != "gen" && cmd != "check" {
        eprintln!("usage: golden gen | golden check");
        return ExitCode::from(2);
    }
    let mut failed = false;
    for (name, width) in FILES {
        let path = golden_dir().join(name);
        let text = match render(width) {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{name}: {e}");
                return ExitCode::FAILURE;
            }
        };
        if cmd == "gen" {
            if let Err(e) = std::fs::write(&path, &text) {
                eprintln!("{name}: cannot write: {e}");
                return ExitCode::FAILURE;
            }
            println!("wrote {name} ({} bytes)", text.len());
        } else {
            match std::fs::read(&path) {
                Ok(old) if old == text.as_bytes() => println!("{name}: ok ({} bytes)", old.len()),
                Ok(_) => {
                    eprintln!("{name}: differs from the writer's output (run `gen`)");
                    failed = true;
                }
                Err(e) => {
                    eprintln!("{name}: cannot read: {e}");
                    failed = true;
                }
            }
        }
    }
    if failed {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
