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
    // riscv reads raw RV32 amounts (low 5 bits, no clamp, no fold):
    // 64 behaves as 0, -1 as 31, 32 as 0 (identity). Same boundary as
    // #24335, third reading. (shl at 32 is filtered out of the family:
    // 2^32-plus results do not fit the riscv `i32` channel.)
    ("riscv", "_64", 24335),
    ("riscv", "_-1", 24335),
    ("riscv", "_32", 24335),
];

#[test]
fn every_driver_agrees_with_the_oracle_on_shifts() {
    let drivers = driver::all();
    assert!(!drivers.is_empty(), "matrix has no drivers");
    let mut failures = Vec::new();
    for case in cases::shifts().into_iter().chain(cases::shifts_wide()) {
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

/// The overflow ratchet: permitted divergences. Entries match by
/// containment (op fragment), because case names end in operands, and
/// name the issue that owns the reconciliation.
const OVERFLOW_RATCHET: &[(&str, &str, u32)] = &[
    // riscv-backend has no lowering for the trapping int ops at all
    // (`UnsupportedOp` at compile time): #24454 owns the gap.
    ("riscv", "add_ovf", 24454),
    ("riscv", "sub_ovf", 24454),
    ("riscv", "mul_ovf", 24454),
    ("riscv", "neg_ovf", 24454),
];

#[test]
fn every_driver_agrees_with_the_oracle_on_int_overflow() {
    let drivers = driver::all();
    let mut failures = Vec::new();
    // The ratchet must pin something: an empty table means the boundary
    // evaporated and this test silently became an agreement check.
    assert!(
        !OVERFLOW_RATCHET.is_empty(),
        "overflow ratchet is empty; the boundary needs re-deriving"
    );
    for case in cases::int_overflow() {
        let want = oracle::run(&case.module);
        for d in &drivers {
            let got = d.run(&case.module);
            let pinned = OVERFLOW_RATCHET
                .iter()
                .find(|(engine, fragment, _)| *engine == d.name() && case.name.contains(fragment));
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
