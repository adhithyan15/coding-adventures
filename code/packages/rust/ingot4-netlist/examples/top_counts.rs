//! Prints the top-level cell and flip-flop counts quoted in the README, per
//! block and in total, for the Tiny Tapeout width (8) and the architectural
//! width (12): `cargo run -p ingot4-netlist --example top_counts`.
//!
//! The same numbers are recomputed and asserted by
//! `tests/test_top.rs::counts_are_consistent_and_match_the_documented_blocks`.

use ingot4_netlist::{block_counts, PROFILE_WIDTHS};

fn main() {
    let counts: Vec<_> = PROFILE_WIDTHS
        .iter()
        .map(|&w| block_counts(w).expect("the profile widths build"))
        .collect();
    println!(
        "{:<26} {:>16} {:>16}",
        "part", "W = 8 cells/flops", "W = 12 cells/flops"
    );
    let names = [
        ("u_dec", "decoder"),
        ("u_alu", "ALU"),
        ("u_acc", "accumulator + carry"),
        ("u_regs", "register file 16x4"),
        ("u_pc", "program counter"),
        ("u_stack", "return stack (3 deep)"),
        ("u_jcn", "jcn_taken"),
    ];
    for (key, label) in names {
        let cell = |c: &ingot4_netlist::TopCounts| {
            let x = c.blocks.iter().find(|(k, _)| *k == key).expect("block").1;
            format!("{} / {}", x.cells, x.flops)
        };
        println!(
            "{label:<26} {:>16} {:>16}",
            cell(&counts[0]),
            cell(&counts[1])
        );
    }
    let row = |label: &str, f: &dyn Fn(&ingot4_netlist::TopCounts) -> String| {
        println!("{label:<26} {:>16} {:>16}", f(&counts[0]), f(&counts[1]));
    };
    row("top glue (all)", &|c| {
        format!("{} / {}", c.top_logic.cells, c.top_logic.flops)
    });
    row("  of which BUF", &|c| format!("{}", c.bufs));
    row("  control logic w/o BUF", &|c| {
        format!("{}", c.top_logic.cells - c.bufs)
    });
    row("TOTAL (flattened)", &|c| {
        format!("{} / {}", c.total.cells, c.total.flops)
    });
}
