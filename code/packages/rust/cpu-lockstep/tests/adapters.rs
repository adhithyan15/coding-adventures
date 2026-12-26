//! The two real oracle adapters, and OBSERVED pins of how they behave.

use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{run_lockstep, ExtFieldSet, Oracle, Termination, Verdict};

fn both(prog: &[u8], bound: u64) -> Verdict {
    let mut a = SimulatorOracle::default();
    let mut b = GateLevelOracle::default();
    let verdict = run_lockstep(&mut [&mut a, &mut b], prog, bound).unwrap();
    // Every agreement these tests rely on covers the extended state at every row.
    if let Verdict::Agree(run) = &verdict {
        run.require_ext_compared(ExtFieldSet::ALL, run.steps + 1)
            .unwrap();
    }
    verdict
}

#[test]
fn names_identify_the_oracles() {
    assert_eq!(SimulatorOracle::new().name(), "intel4004-simulator");
    assert_eq!(GateLevelOracle::new().name(), "intel4004-gatelevel");
}

#[test]
fn ldm_then_hlt_agrees_on_both() {
    let Verdict::Agree(run) = both(&[0xD5, 0x01], 10) else {
        panic!()
    };
    assert_eq!(run.steps, 2);
    assert_eq!(run.final_state.acc, 5);
    assert!(run.final_state.halted);
}

#[test]
fn load_rejects_an_oversized_image_without_panicking() {
    let big = vec![0u8; 4097];
    assert!(SimulatorOracle::new().load(&big).is_err());
    assert!(GateLevelOracle::new().load(&big).is_err());
}

#[test]
fn step_after_halt_is_an_error_on_both() {
    for o in [
        &mut SimulatorOracle::new() as &mut dyn Oracle,
        &mut GateLevelOracle::new(),
    ] {
        o.reset();
        o.load(&[0x01]).unwrap();
        o.step().unwrap();
        assert!(o.step().is_err());
    }
}

/// OBSERVED: a fourth nested call silently overwrites the oldest return address,
/// on both oracles (PF46 section 5: no overflow detection).  The program nests
/// four JMS; after the fourth, slot 0 holds 0x00B instead of 0x002.
#[test]
fn observed_four_deep_call_overwrites_the_oldest_return_address() {
    let prog = [
        0x50, 0x03, // 000 JMS 0x003
        0x01, //       002 HLT
        0x50, 0x06, // 003 JMS 0x006
        0xC0, //       005 BBL 0
        0x50, 0x09, // 006 JMS 0x009
        0xC0, //       008 BBL 0
        0x50, 0x0C, // 009 JMS 0x00C
        0xC0, //       00B BBL 0
        0xC0, //       00C BBL 0
    ];
    let Verdict::Agree(run) = both(&prog, 4) else {
        panic!("oracles disagree on stack wrap")
    };
    assert_eq!(run.final_state.stack, [0x00B, 0x005, 0x008]);
    assert_eq!(run.final_state.stack_ptr, 1);
    // The returns then cycle through the corrupted address and never reach HLT.
    let Verdict::Agree(run) = both(&prog, 200) else {
        panic!()
    };
    assert_eq!(run.termination, Termination::BoundReached);
}

/// OBSERVED: after HLT both oracles leave the PC one past the HLT byte, while
/// PF46 section 4.2 row 14 says "PC frozen".  A netlist that freezes the PC *at*
/// the HLT byte would be reported by the final-PC comparison.
#[test]
fn observed_pc_after_hlt_is_one_past_the_hlt_byte() {
    let Verdict::Agree(run) = both(&[0x00, 0x00, 0x01], 10) else {
        panic!()
    };
    assert_eq!(run.final_state.pc, 3);
}

/// OBSERVED: both oracles refuse the unimplemented bytes 0x02-0x0F and 0xFE-0xFF,
/// whereas PF46 section 4.3 says Ingot-4 decodes them as NOP.  The harness reports
/// this as a clean harness error (the spec says Tier D bytes are netlist-only checks).
#[test]
fn observed_oracles_reject_tier_d_bytes_that_the_netlist_treats_as_nop() {
    let mut a = SimulatorOracle::new();
    let mut b = GateLevelOracle::new();
    let e = run_lockstep(&mut [&mut a, &mut b], &[0x02, 0x01], 10).unwrap_err();
    assert!(matches!(
        e,
        cpu_lockstep::LockstepError::AllOraclesFailed { step: 1, .. }
    ));
}

#[test]
fn mnemonic_dialects_normalise_to_the_same_row() {
    // JCN prints differently in the two oracles; the lock-step still agrees.
    let prog = [0xD0, 0x14, 0x05, 0x00, 0x00, 0x01]; // LDM 0; JCN 4,5; NOP..; HLT
    assert!(matches!(both(&prog, 10), Verdict::Agree(_)));
}
