//! Shift-family agreement (`#24431`, `#24335`).
//!
//! Every shift case runs on the live `vm-core` oracle and on every
//! registered driver. There are no hardcoded expectations: the oracle is
//! executed, so this test pins the engines' real contract.
//!
//! Ratchet: the saturate-vs-mask boundary (`#24335`) is pinned below. A
//! case that diverges where no rule allows it fails; a case that AGREES
//! where a rule expects divergence also fails, so reconciling the spec
//! forces the ratchet (and the issue) to be updated, never silently.

use iir_engine_matrix::{cases, driver, oracle};

/// (engine, case-name suffix, issue) — the only permitted divergences.
const RATCHET: &[(&str, &str, u32)] = &[
    ("aarch64", "_64", 24335),
    ("aarch64", "_-1", 24335),
    // Executed proof of #24434: the folder maps negative amounts to 63
    // (`as u32` then `min`) while vm-core clamps them to 0.
    ("jit", "_-1", 24434),
];

#[test]
fn every_driver_agrees_with_the_oracle_on_shifts() {
    let drivers = driver::all();
    assert!(!drivers.is_empty(), "matrix has no drivers");
    let mut failures = Vec::new();
    for case in cases::shifts() {
        let want = oracle::run(&case.module);
        for d in &drivers {
            let got = d.run(&case.module);
            let pinned = RATCHET
                .iter()
                .find(|(engine, suffix, _)| *engine == d.name() && case.name.ends_with(suffix));
            match (want.agrees(&got), pinned) {
                (true, None) | (false, Some(_)) => {}
                (false, None) => failures.push(format!(
                    "NEW divergence {} on {}: oracle {want:?}, driver {got:?} (file it)",
                    case.name,
                    d.name(),
                )),
                (true, Some((_, _, issue))) => failures.push(format!(
                    "stale ratchet {} on {}: agreed, update the table and #{issue}",
                    case.name,
                    d.name(),
                )),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "matrix findings ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
    // The ratchet must pin something: an empty table means the boundary
    // evaporated and this test silently became an agreement check.
    assert!(
        !RATCHET.is_empty(),
        "ratchet table is empty; the boundary needs re-deriving"
    );
}

/// The overflow ratchet: permitted divergences, same rules as above.
/// Starts empty: the first run discovers what the engines do, and every
/// entry added here names the issue that owns the reconciliation.
const OVERFLOW_RATCHET: &[(&str, &str, u32)] = &[];

#[test]
fn every_driver_agrees_with_the_oracle_on_int_overflow() {
    let drivers = driver::all();
    let mut failures = Vec::new();
    for case in cases::int_overflow() {
        let want = oracle::run(&case.module);
        for d in &drivers {
            let got = d.run(&case.module);
            let pinned = OVERFLOW_RATCHET
                .iter()
                .find(|(engine, suffix, _)| *engine == d.name() && case.name.ends_with(suffix));
            match (want.agrees(&got), pinned) {
                (true, None) | (false, Some(_)) => {}
                (false, None) => failures.push(format!(
                    "NEW divergence {} on {}: oracle {want:?}, driver {got:?} (file it)",
                    case.name,
                    d.name(),
                )),
                (true, Some((_, _, issue))) => failures.push(format!(
                    "stale ratchet {} on {}: agreed, update the table and #{issue}",
                    case.name,
                    d.name(),
                )),
            }
        }
    }
    assert!(
        failures.is_empty(),
        "matrix findings ({}):\n{}",
        failures.len(),
        failures.join("\n")
    );
}
