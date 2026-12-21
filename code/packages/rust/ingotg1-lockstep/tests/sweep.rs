//! The G1-08 mutation sweep: every single-cell fault of the flattened chip, against the whole
//! stimulus, with every survivor accounted for.
//!
//! `#[ignore]`d in the default profile: it simulates 5,446 mutated chips and runs the two
//! exhaustive probes against the survivors. BUILD runs it in release:
//! `cargo test --release -p ingotg1-lockstep --test sweep -- --ignored full_sweep`.
//!
//! What is asserted:
//!
//! * the healthy chip agrees with every reference (the sweep refuses to start otherwise);
//! * at least 99% of the mutants that are *faults* are killed (a stuck-at fault at the constant
//!   a cell always carries is not a fault, see [`ingotg1_lockstep::classify`]);
//! * **every** survivor is in the table below with its reason, and the table has no entry that
//!   did not survive. A new survivor (a changed netlist, a weaker stimulus) fails this test and
//!   has to be explained here.

mod common;

use common::*;
use ingotg1_lockstep::classify::{classify, Explanation};
use ingotg1_lockstep::corpus;
use ingotg1_lockstep::mutation::{all_indices, plan, sweep};
use std::collections::BTreeMap;

/// Cells whose output nothing reads: dead logic of the design (a finding, not a harness gap).
const DEAD: [(&str, &str); 8] = [
    ("u_front_u_and4_0", "decoder line with no consumer in build_top (h_mov: a two-register MOV needs no write line of its own)"),
    ("u_front_u_and4_1", "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_2", "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_3", "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_4", "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_5", "decoder product term of a line build_top leaves unconnected"),
    ("u_vga_u_and2_18", "carry out of the top bit of the brick's h counter: never read"),
    ("u_vga_u_and2_28", "carry out of the top bit of the brick's v counter: never read"),
];

/// Cells that decode a constant of the timing counters and ignore a bit that is 0 in that
/// constant: the counter never reaches the constant with that bit set, so the mutant is the
/// healthy chip on every reachable state (the timing probe checks all 420,000 positions).
const RANGE: [(&str, &str); 14] = [
    ("u_lead_u_not_1", "h' = 783 decode ignoring h5: 815 > 799"),
    ("u_lead_u_not_2", "h' = 783 decode ignoring h6: 847 > 799"),
    ("u_lead_u_not_3", "h' = 783 decode ignoring h7: 911 > 799"),
    ("u_lead_u_not_5", "v' = 524 decode ignoring v0: 525 > 524"),
    ("u_lead_u_not_6", "v' = 524 decode ignoring v1: 526 > 524"),
    ("u_lead_u_not_7", "v' = 524 decode ignoring v4: 540 > 524"),
    ("u_lead_u_not_8", "v' = 524 decode ignoring v5: 556 > 524"),
    ("u_lead_u_not_9", "v' = 524 decode ignoring v6: 588 > 524"),
    ("u_lead_u_not_10", "v' = 524 decode ignoring v7: 652 > 524"),
    ("u_lead_u_not_11", "v' = 524 decode ignoring v8: 780 > 524"),
    (
        "u_lead_u_not_14",
        "pre-roll decode h'[9:4] = 49 ignoring bit 1: 51 > 49",
    ),
    (
        "u_lead_u_not_15",
        "pre-roll decode h'[9:4] = 49 ignoring bit 2: 53 > 49",
    ),
    (
        "u_lead_u_not_16",
        "pre-roll decode h'[9:4] = 49 ignoring bit 3: 57 > 49",
    ),
    (
        "u_lead_u_and4_3",
        "AND of not-v4..v7 inside the v' = 524 decode: OR or stuck-1 differ only at 524 + 16k",
    ),
];

/// A decoder product term shadowed by the mask unit's priority.
const SHADOWED: [(&str, &str); 1] = [(
    "u_front_u_not_8",
    "the mset term for 0xE4 ignoring ir0 also fires on MNOT (0xE5); MNOT has priority over MSET in the mask unit (mask.rs), so the result is the same",
)];

#[test]
#[ignore = "5,446 mutated chips and the exhaustive probes: run in release by BUILD (--ignored full_sweep)"]
fn full_sweep() {
    let chip = chip();
    let flat = flat();
    // The whole stimulus: three mixed batches (random programs, past-END goldens, timing carries,
    // hold), the six acceptance batches, and the past-END batch.
    let mut batches = Vec::new();
    for seed in 1..=3 {
        batches.push(corpus::mixed(seed, 1700).unwrap());
    }
    batches.extend(corpus::acceptance().unwrap());
    batches.extend(corpus::past_end(3).unwrap());
    let refs = refs(batches);

    let report = sweep(&chip, &refs, all_indices(&flat)).unwrap();
    println!("{report}");
    assert_eq!(report.total, plan(&flat).len());

    let why = classify(&chip, &report.survivors).unwrap();
    let mut noop = 0;
    let mut by_cell: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (s, w) in &why {
        match w {
            Explanation::ConstantNoOp => noop += 1,
            Explanation::DeadLogic => {
                assert!(
                    DEAD.iter().any(|d| d.0 == s.mutation.name),
                    "new dead logic: {}",
                    s.mutation.label()
                );
                by_cell
                    .entry(s.mutation.name.clone())
                    .or_default()
                    .push("dead".into());
            }
            Explanation::Equivalent(probes) => {
                assert!(
                    RANGE
                        .iter()
                        .chain(SHADOWED.iter())
                        .any(|d| d.0 == s.mutation.name),
                    "new equivalent survivor: {}",
                    s.mutation.label()
                );
                assert_eq!(probes.len(), 2, "equivalent on both probes");
                by_cell
                    .entry(s.mutation.name.clone())
                    .or_default()
                    .push("equivalent".into());
            }
            Explanation::Unexplained(m) => {
                panic!("UNEXPLAINED survivor {}: {m}", s.mutation.label())
            }
        }
    }
    // every table entry is real: no explanation without a survivor
    for (name, _) in DEAD.iter().chain(RANGE.iter()).chain(SHADOWED.iter()) {
        assert!(
            by_cell.contains_key(*name),
            "{name} is in the table but no mutant of it survived"
        );
    }
    let faults = report.total - noop;
    let pct = 100.0 * report.killed as f64 / faults as f64;
    println!(
        "mutants {} = {} no-op edits + {} faults; faults killed {} ({pct:.2}%); survivors {}: \
         {noop} no-op, {} dead logic, {} equivalent",
        report.total,
        noop,
        faults,
        report.killed,
        report.survivors.len(),
        why.iter().filter(|w| w.1 == Explanation::DeadLogic).count(),
        why.iter()
            .filter(|w| matches!(w.1, Explanation::Equivalent(_)))
            .count(),
    );
    assert!(pct >= 99.0, "{pct:.2}% of the faults killed");
    assert!(
        report.by.reset > 0 && report.by.state > 0 && report.by.pin > 0,
        "{:?}",
        report.by
    );
    assert!(report.percent_killed() >= 98.0, "{report}");
}
