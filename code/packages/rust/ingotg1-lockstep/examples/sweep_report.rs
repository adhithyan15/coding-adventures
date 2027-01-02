//! Prints the mutation-sweep numbers quoted in the README: `cargo run --release -p
//! ingotg1-lockstep --example sweep_report`. It asserts nothing; `tests/sweep.rs` does.

use ingotg1_lockstep::classify::{classify, noop_indices, Explanation};
use ingotg1_lockstep::corpus;
use ingotg1_lockstep::mutation::{all_indices, plan, sweep};
use ingotg1_lockstep::Reference;
use ingotg1_netlist::build_top;

fn main() {
    let nl = build_top(4, 8).expect("the chip builds");
    let flat = nl.flatten().expect("flattens");
    println!(
        "cells {}  mutants {}",
        flat.stats().total_cells,
        plan(&flat).len()
    );
    // The sweep's own stimulus: the same batches tests/sweep.rs runs.
    let refs: Vec<Reference> = corpus::sweep_batches()
        .expect("batches")
        .into_iter()
        .map(|b| Reference::build(b).expect("reference"))
        .collect();
    let t = std::time::Instant::now();
    let report = sweep(&nl, &refs, all_indices(&flat)).expect("sweep");
    println!("{report}");
    println!("elapsed {:?}", t.elapsed());
    let t = std::time::Instant::now();
    let why = classify(&nl, &report.survivors).expect("classify");
    let (mut c, mut d, mut e, mut u) = (0, 0, 0, Vec::new());
    for (s, w) in &why {
        match w {
            Explanation::ConstantNoOp => c += 1,
            Explanation::DeadLogic => d += 1,
            Explanation::Equivalent(_) => e += 1,
            Explanation::Unexplained(m) => u.push((s.mutation.label(), m.clone())),
        }
    }
    println!(
        "constant no-op {c}  dead logic {d}  equivalent on probes {e}  unexplained {}",
        u.len()
    );
    for x in u {
        println!("  UNEXPLAINED {x:?}");
    }
    println!("classify elapsed {:?}", t.elapsed());
    let noops = noop_indices(&nl).expect("noops").len();
    let faults = report.total - noops;
    println!(
        "mutants {} = {noops} no-op edits + {faults} faults; faults killed {} ({:.2}%); raw {:.2}%",
        report.total,
        report.killed,
        100.0 * report.killed as f64 / faults as f64,
        report.percent_killed()
    );
}
