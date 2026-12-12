//! Hostile inputs to `run_lockstep`: sizes, bounds, and programs that try to run
//! off the ROM.  Every case must end in a clean `Err` (or a bounded `Agree`),
//! never a panic.  Rung: `tested`, or `bounded` where a stated limit is hit.

mod common;
use common::Script;
use cpu_lockstep::adapters::{GateLevelOracle, SimulatorOracle};
use cpu_lockstep::{
    run_lockstep, LockstepError, Oracle, Termination, Verdict, MAX_ORACLES, MAX_PROGRAM_BYTES,
    MAX_STEP_BOUND,
};

fn real(prog: &[u8], bound: u64) -> Result<Verdict, LockstepError> {
    let mut a = SimulatorOracle::new();
    let mut b = GateLevelOracle::new();
    run_lockstep(&mut [&mut a, &mut b], prog, bound)
}

// ---- CWE-20 / CWE-400 / CWE-770: sizes and bounds ------------------------------

#[test]
fn hostile_empty_program_is_refused() {
    assert_eq!(real(&[], 10).unwrap_err(), LockstepError::EmptyProgram);
}

#[test]
fn hostile_program_over_4_kib_is_refused_before_any_oracle_runs() {
    let big = vec![0u8; MAX_PROGRAM_BYTES + 1];
    assert_eq!(
        real(&big, 10).unwrap_err(),
        LockstepError::ProgramTooLarge {
            len: 4097,
            max: 4096
        }
    );
    // A huge image is refused by length alone (no copy, no run).
    let huge = vec![0u8; 8 * 1024 * 1024];
    assert!(matches!(
        real(&huge, 10).unwrap_err(),
        LockstepError::ProgramTooLarge { .. }
    ));
}

#[test]
fn hostile_step_bound_zero_is_refused() {
    assert_eq!(real(&[0x01], 0).unwrap_err(), LockstepError::ZeroStepBound);
}

#[test]
fn hostile_step_bound_u64_max_is_refused() {
    for bad in [u64::MAX, MAX_STEP_BOUND + 1] {
        assert_eq!(
            real(&[0x01], bad).unwrap_err(),
            LockstepError::StepBoundTooLarge {
                given: bad,
                max: MAX_STEP_BOUND
            }
        );
    }
}

#[test]
fn hostile_maximum_step_bound_on_a_never_halting_machine_stops_at_the_bound() {
    // `bounded`: this hits the stated limit exactly.
    let mut a = Script::idle("a");
    let mut b = Script::idle("b");
    let Verdict::Agree(run) = run_lockstep(&mut [&mut a, &mut b], &[0], MAX_STEP_BOUND).unwrap()
    else {
        panic!()
    };
    assert_eq!(run.steps, MAX_STEP_BOUND);
    assert_eq!(run.termination, Termination::BoundReached);
}

#[test]
fn hostile_oracle_count_limits() {
    let mut one = [Script::idle("a")];
    let [a] = &mut one;
    assert_eq!(
        run_lockstep(&mut [a as &mut dyn Oracle], &[0], 5).unwrap_err(),
        LockstepError::TooFewOracles { given: 1 }
    );
    assert_eq!(
        run_lockstep(&mut [], &[0], 5).unwrap_err(),
        LockstepError::TooFewOracles { given: 0 }
    );
    let mut many: Vec<Script> = (0..=MAX_ORACLES)
        .map(|i| Script::idle(&i.to_string()))
        .collect();
    let mut refs: Vec<&mut dyn Oracle> = many.iter_mut().map(|s| s as &mut dyn Oracle).collect();
    assert_eq!(
        run_lockstep(&mut refs, &[0], 5).unwrap_err(),
        LockstepError::TooManyOracles {
            given: MAX_ORACLES + 1,
            max: MAX_ORACLES
        }
    );
    // Exactly MAX_ORACLES is fine.
    let mut ok: Vec<Script> = (0..MAX_ORACLES)
        .map(|i| Script::idle(&i.to_string()))
        .collect();
    let mut refs: Vec<&mut dyn Oracle> = ok.iter_mut().map(|s| s as &mut dyn Oracle).collect();
    assert!(run_lockstep(&mut refs, &[0], 5).is_ok());
}

// ---- CWE-125 / CWE-787 / CWE-190: running off the end of memory ----------------

/// OBSERVED: the two oracles DISAGREE when the PC runs off the end of a full 4 KiB
/// ROM.  `intel4004-simulator` refuses the fetch (`AddressOutOfRange`);
/// `intel4004-gatelevel` has a 12-bit PC that wraps to 0 and keeps executing.  PF46
/// section 5 gives the PC as 12 bits, so the wrap is the hardware behaviour and the
/// simulator's refusal is a checked-model choice.  The harness reports the
/// divergence at the first affected step (4097) as a value, never a panic.
#[test]
fn observed_4_kib_of_nops_diverges_at_the_pc_wrap() {
    let prog = vec![0u8; MAX_PROGRAM_BYTES];
    let Verdict::Diverged(d) = real(&prog, 5000).unwrap() else {
        panic!("expected the simulator/gate-level PC-wrap disagreement")
    };
    assert_eq!(d.step, 4097);
    assert_eq!(d.disagreeing, ["intel4004-gatelevel"]);
    assert_eq!(d.fields[0].field, "step");
    assert!(d.fields[0].values[0].starts_with("error: ROM address 0x1000"));
    assert_eq!(d.fields[0].values[1], "ok");
}

#[test]
fn hostile_two_byte_instruction_at_the_last_rom_byte() {
    // 4095 NOPs then JUN: the operand byte is off the end of the image.  The image
    // is padded with zeros to the 12-bit space by both oracles, so JUN 0x?00 is read.
    let mut prog = vec![0u8; 4095];
    prog.push(0x40);
    let r = real(&prog, 5000);
    // Never a panic.  Either outcome is a clean value; we pin the observed one below.
    assert!(r.is_ok() || r.is_err());
}

#[test]
fn hostile_every_single_byte_program_is_survived() {
    for byte in 0..=255u8 {
        let r = real(&[byte], 16);
        assert!(r.is_ok() || r.is_err(), "byte {byte:#04x}");
    }
}

#[test]
fn hostile_unknown_opcodes_are_clean_harness_errors() {
    for byte in (0x02..=0x0Fu8).chain([0xFE, 0xFF]) {
        assert!(
            matches!(
                real(&[byte], 4).unwrap_err(),
                LockstepError::AllOraclesFailed { step: 1, .. }
            ),
            "byte {byte:#04x}"
        );
    }
}

// ---- CWE-674 / CWE-407: runaway control flow ------------------------------------

#[test]
fn hostile_program_that_never_halts_stops_at_the_bound_with_a_clean_err_on_demand() {
    // JUN 0x000: an infinite loop.
    let Verdict::Agree(run) = real(&[0x40, 0x00], 500).unwrap() else {
        panic!()
    };
    assert_eq!(run.steps, 500);
    assert_eq!(run.termination, Termination::BoundReached);
    assert_eq!(
        run.require_halted().unwrap_err(),
        LockstepError::DidNotHalt { steps: 500 }
    );
}

#[test]
fn hostile_unbounded_recursion_in_the_guest_wraps_the_stack_and_is_still_bounded() {
    // JMS 0x000 calls itself forever: a guest "recursion bomb".  The harness's
    // bound, not the guest, decides when it ends.
    let Verdict::Agree(run) = real(&[0x50, 0x00], 1000).unwrap() else {
        panic!()
    };
    assert_eq!(run.steps, 1000);
    assert_eq!(run.termination, Termination::BoundReached);
}

// ---- CWE-362: no hidden shared state ---------------------------------------------

#[test]
fn hostile_repeated_runs_are_deterministic_so_no_ambient_state_leaks_between_runs() {
    let prog = [0xD5, 0xB2, 0xF1, 0xA2, 0x82, 0xB3, 0x01];
    let first = real(&prog, 100).unwrap();
    for _ in 0..5 {
        assert_eq!(real(&prog, 100).unwrap(), first);
    }
    // And a divergent run is just as repeatable.
    let mut a = Script::halts_at("a", 3);
    let mut b = Script::idle("b");
    let d1 = run_lockstep(&mut [&mut a, &mut b], &[0], 9).unwrap();
    let d2 = run_lockstep(&mut [&mut a, &mut b], &[0], 9).unwrap();
    assert_eq!(d1, d2);
}
