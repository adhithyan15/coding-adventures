//! The G1-08 mutation sweep: every single-cell fault of the flattened chip, against the whole
//! stimulus, with every survivor accounted for.
//!
//! `#[ignore]`d in the default profile: it simulates 5,446 mutated chips and runs the two
//! probes (exhaustive over the 420,000 beam positions at one tick, tested over the decode space)
//! against the survivors. BUILD runs it in release:
//! `cargo test --release -p ingotg1-lockstep --test sweep -- --ignored full_sweep`.
//!
//! What is asserted:
//!
//! * the healthy chip agrees with every reference (the sweep refuses to start otherwise);
//! * the numbers quoted in the spec and the README are pinned: 5,446 edits = 38 no-ops + 5,408
//!   faults, 5,360 killed (99.11% of the faults of this plan: output faults of single cells);
//! * no-op edits are found over the **whole plan** (not only among the survivors) and none of
//!   them is ever killed;
//! * **every** survivor is in the tables below, keyed on (cell, fault), with its reason, and
//!   the tables have no entry that did not survive. A new survivor (a changed netlist, a weaker
//!   stimulus) fails this test and has to be explained here.

mod common;

use common::*;
use ingotg1_lockstep::classify::{classify, noop_indices, Explanation};
use ingotg1_lockstep::corpus;
use ingotg1_lockstep::mutation::{all_indices, plan, sweep};
use std::collections::{BTreeMap, BTreeSet};

/// The four faults of a four-input AND that the plan holds (`label` without the cell name).
const AND4_FAULTS: [&str; 4] = [
    "AND4 -> OR4",
    "AND4 -> NAND4",
    "AND4 output stuck-at-0",
    "AND4 output stuck-at-1",
];
/// The same for a two-input AND.
const AND2_FAULTS: [&str; 4] = [
    "AND2 -> OR2",
    "AND2 -> NAND2",
    "AND2 output stuck-at-0",
    "AND2 output stuck-at-1",
];

/// Cells whose output nothing reads: dead logic of the design (a finding, not a harness gap).
/// Every fault of the cell survives.
const DEAD: [(&str, &[&str], &str); 8] = [
    ("u_front_u_and4_0", &AND4_FAULTS, "decoder line with no consumer in build_top (h_mov: a two-register MOV needs no write line of its own)"),
    ("u_front_u_and4_1", &AND4_FAULTS, "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_2", &AND4_FAULTS, "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_3", &AND4_FAULTS, "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_4", &AND4_FAULTS, "decoder product term of a line build_top leaves unconnected"),
    ("u_front_u_and4_5", &AND4_FAULTS, "decoder product term of a line build_top leaves unconnected"),
    ("u_vga_u_and2_18", &AND2_FAULTS, "carry out of the top bit of the brick's h counter: never read"),
    ("u_vga_u_and2_28", &AND2_FAULTS, "carry out of the top bit of the brick's v counter: never read"),
];

const NOT_AT_1: &[&str] = &["NOT output stuck-at-1"];

/// Cells that decode a constant of the timing counters and ignore a bit that is 0 in that
/// constant: the counter never reaches the constant with that bit set, so the mutant is the
/// healthy chip on every state of the two probes. Each reason is the hand argument (the
/// timing probe is exhaustive over the 420,000 beam positions at one tick, which confirms it).
const RANGE: [(&str, &[&str], &str); 14] = [
    (
        "u_lead_u_not_1",
        NOT_AT_1,
        "h' = 783 decode ignoring h5: 815 > 799",
    ),
    (
        "u_lead_u_not_2",
        NOT_AT_1,
        "h' = 783 decode ignoring h6: 847 > 799",
    ),
    (
        "u_lead_u_not_3",
        NOT_AT_1,
        "h' = 783 decode ignoring h7: 911 > 799",
    ),
    (
        "u_lead_u_not_5",
        NOT_AT_1,
        "v' = 524 decode ignoring v0: 525 > 524",
    ),
    (
        "u_lead_u_not_6",
        NOT_AT_1,
        "v' = 524 decode ignoring v1: 526 > 524",
    ),
    (
        "u_lead_u_not_7",
        NOT_AT_1,
        "v' = 524 decode ignoring v4: 540 > 524",
    ),
    (
        "u_lead_u_not_8",
        NOT_AT_1,
        "v' = 524 decode ignoring v5: 556 > 524",
    ),
    (
        "u_lead_u_not_9",
        NOT_AT_1,
        "v' = 524 decode ignoring v6: 588 > 524",
    ),
    (
        "u_lead_u_not_10",
        NOT_AT_1,
        "v' = 524 decode ignoring v7: 652 > 524",
    ),
    (
        "u_lead_u_not_11",
        NOT_AT_1,
        "v' = 524 decode ignoring v8: 780 > 524",
    ),
    (
        "u_lead_u_not_14",
        NOT_AT_1,
        "pre-roll decode h'[9:4] = 49 ignoring bit 1: 51 > 49",
    ),
    (
        "u_lead_u_not_15",
        NOT_AT_1,
        "pre-roll decode h'[9:4] = 49 ignoring bit 2: 53 > 49",
    ),
    (
        "u_lead_u_not_16",
        NOT_AT_1,
        "pre-roll decode h'[9:4] = 49 ignoring bit 3: 57 > 49",
    ),
    (
        "u_lead_u_and4_3",
        &["AND4 -> OR4", "AND4 output stuck-at-1"],
        "AND of not-v4..v7 inside the v' = 524 decode: OR or stuck-1 differ only at 524 + 16k",
    ),
];

/// A decoder product term shadowed by the mask unit's priority.
const SHADOWED: [(&str, &[&str], &str); 1] = [(
    "u_front_u_not_8",
    NOT_AT_1,
    "the mset term for 0xE4 ignoring ir0 also fires on MNOT (0xE5); MNOT has priority over MSET in the mask unit (mask.rs), so the result is the same",
)];

/// The label of a fault without its cell name.
fn fault_of(m: &ingotg1_lockstep::mutation::Mutation) -> String {
    m.label()
        .strip_prefix(&format!("{}: ", m.name))
        .unwrap_or_default()
        .to_string()
}

#[test]
#[ignore = "5,446 mutated chips and the probes: run in release by BUILD (--ignored full_sweep)"]
fn full_sweep() {
    let chip = chip();
    let flat = flat();
    // The whole stimulus: three mixed batches (random programs, past-END goldens, timing carries,
    // hold), the six acceptance batches, the past-END batch, the reset entry and the tour.
    let refs = refs(corpus::sweep_batches().unwrap());

    let report = sweep(&chip, &refs, all_indices(&flat)).unwrap();
    println!("{report}");
    let full = plan(&flat);
    assert_eq!(report.total, full.len());

    // No-op edits over the whole plan: none was killed.
    let noops = noop_indices(&chip).unwrap();
    let survivors: BTreeSet<usize> = report.survivors.iter().map(|s| s.index).collect();
    for i in &noops {
        assert!(
            survivors.contains(i),
            "a no-op edit was counted as killed: {}",
            full[*i].label()
        );
    }

    // The pinned numbers of the spec and the README.
    assert_eq!(report.total, 5446);
    assert_eq!(noops.len(), 38);
    let faults = report.total - noops.len();
    assert_eq!(faults, 5408);
    assert_eq!(report.killed, 5360);
    assert_eq!(
        (report.by.reset, report.by.state, report.by.pin),
        (260, 5094, 6)
    );
    let pct = 100.0 * report.killed as f64 / faults as f64;
    assert!(pct >= 99.0, "{pct:.2}% of the faults killed");

    // Every survivor, keyed on (cell, fault), against the tables.
    let why = classify(&chip, &report.survivors).unwrap();
    let mut observed: BTreeMap<(String, String), &'static str> = BTreeMap::new();
    for (s, w) in &why {
        let class = match w {
            Explanation::ConstantNoOp => "no-op",
            Explanation::DeadLogic => "dead",
            Explanation::Equivalent(probes) => {
                assert_eq!(probes.len(), 2, "equivalent on both probes");
                "equivalent"
            }
            Explanation::Unexplained(m) => {
                panic!("UNEXPLAINED survivor {}: {m}", s.mutation.label())
            }
        };
        observed.insert((s.mutation.name.clone(), fault_of(&s.mutation)), class);
    }
    let mut expected: BTreeMap<(String, String), &'static str> = BTreeMap::new();
    for i in &noops {
        expected.insert((full[*i].name.clone(), fault_of(&full[*i])), "no-op");
    }
    for (cell, faults, _) in DEAD {
        for f in faults {
            expected.insert((cell.to_string(), (*f).to_string()), "dead");
        }
    }
    for (cell, faults, _) in RANGE.iter().chain(SHADOWED.iter()) {
        for f in *faults {
            expected.insert((cell.to_string(), (*f).to_string()), "equivalent");
        }
    }
    let new: Vec<_> = observed
        .iter()
        .filter(|(k, v)| expected.get(*k) != Some(*v))
        .collect();
    let gone: Vec<_> = expected
        .iter()
        .filter(|(k, v)| observed.get(*k) != Some(*v))
        .collect();
    assert!(
        new.is_empty(),
        "survivors the tables do not explain: {new:?}"
    );
    assert!(
        gone.is_empty(),
        "table entries that did not survive: {gone:?}"
    );
    assert_eq!(observed.len(), 86);

    println!(
        "mutants {} = {} no-op edits + {faults} faults; faults killed {} ({pct:.2}%); survivors {}",
        report.total,
        noops.len(),
        report.killed,
        report.survivors.len(),
    );
    assert!(
        report.by.reset > 0 && report.by.state > 0 && report.by.pin > 0,
        "{:?}",
        report.by
    );
}
