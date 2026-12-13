//! # Golden files: the Verilog of the two Ingot-4 tops, byte for byte
//!
//! `golden/ingot4_top_w8.v` and `golden/ingot4_top_w12.v` are embedded at
//! compile time (`include_str!`, so the test needs no file-system access and
//! no path handling that could differ on Windows) and compared with a fresh
//! `from_netlist` + `write_verilog`. To regenerate after an intended change:
//!
//! ```text
//!   cargo run -p hnl-verilog --example golden -- gen
//! ```
//!
//! and review the diff: it is the Verilog that goes to fabrication.

mod common;

use common::{ident, ingot4_top, read_back};
use hnl_verilog::write_verilog;

const W8: &str = include_str!("../golden/ingot4_top_w8.v");
const W12: &str = include_str!("../golden/ingot4_top_w12.v");

fn check(width: usize, golden: &str) {
    let net = ingot4_top(width);
    let text = write_verilog(&net).unwrap();
    if text != golden {
        let line = text
            .lines()
            .zip(golden.lines())
            .position(|(a, b)| a != b)
            .map_or(0, |n| n + 1);
        panic!(
            "golden W={width} is stale (first difference at line {line}); \
             run `cargo run -p hnl-verilog --example golden -- gen`"
        );
    }
}

#[test]
fn ingot4_w8_matches_its_golden_file() {
    check(8, W8);
}

#[test]
fn ingot4_w12_matches_its_golden_file() {
    check(12, W12);
}

#[test]
fn the_golden_headers_name_the_hnlf_identity_of_the_design() {
    for (width, golden) in [(8usize, W8), (12, W12)] {
        let net = ingot4_top(width);
        let want = format!("// source {}", ident(&net));
        assert_eq!(golden.lines().nth(1), Some(want.as_str()), "W={width}");
        assert_eq!(golden.lines().next(), Some("// hnl-verilog 1"));
        assert!(golden.contains(&format!("module \\ingot4_top_w{width} (\n")));
    }
}

#[test]
fn the_golden_files_read_back_to_the_designs_they_name() {
    for (width, golden) in [(8usize, W8), (12, W12)] {
        let back = read_back(golden).unwrap_or_else(|e| panic!("W={width}: {e}"));
        assert_eq!(ident(&back), ident(&ingot4_top(width)), "W={width}");
    }
}

#[test]
fn the_two_tops_are_two_different_files() {
    // Different identities, different module names, same port shape: a guard
    // against committing the same file twice.
    assert_ne!(W8, W12);
    assert!(W8.contains("output wire [7:0] \\rom_addr"));
    assert!(W12.contains("output wire [11:0] \\rom_addr"));
}

#[test]
fn the_golden_files_use_unix_line_endings_and_ascii_only() {
    for golden in [W8, W12] {
        assert!(golden.is_ascii());
        assert!(!golden.contains('\r'));
        assert!(golden.ends_with("endmodule\n"));
    }
}
