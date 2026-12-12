//! G1 unit tests for the normaliser and the runner, driven by mock oracles.

mod common;
use common::{MiniCpu, Script, ADD_PROGRAM};
use cpu_lockstep::state::{normalise_mnemonic, FIELD_NAMES};
use cpu_lockstep::{
    normalise, run_lockstep, ArchState, LockstepError, Oracle, Termination, Verdict, FIELD_COUNT,
    HISTORY_DEPTH,
};

fn agree(a: &mut dyn Oracle, b: &mut dyn Oracle, prog: &[u8], bound: u64) -> Verdict {
    run_lockstep(&mut [a, b], prog, bound).unwrap()
}

#[test]
fn normaliser_folds_dialects_and_keeps_values_unmasked() {
    assert_eq!(normalise_mnemonic("JCN 0x4,0x0E"), "JCN");
    assert_eq!(normalise_mnemonic("JCN 4,0E"), "JCN");
    assert_eq!(normalise_mnemonic("ld r3"), "LD");
    assert_eq!(normalise_mnemonic("   "), "");
    // Control characters and over-long text are neutralised (log injection).
    assert_eq!(normalise_mnemonic("A\u{1b}[31mB\nC"), "A31MB");
    assert_eq!(normalise_mnemonic("ABCDEFGHIJKLMNOP"), "ABCDEFGH");
    // acc out of the architectural 4 bits: must stay visible
    let mut regs = [0u8; 16];
    regs[15] = 9;
    let st = ArchState {
        acc: 0x1F,
        carry: true,
        regs,
        stack: [1, 2, 3],
        stack_ptr: 2,
        halted: true,
        ..ArchState::default()
    };
    let row = normalise(7, 0x123, "XCH R15", &st);
    let f = row.fields();
    assert_eq!(f.len(), FIELD_COUNT);
    assert_eq!(FIELD_NAMES.len(), FIELD_COUNT);
    assert_eq!(f[0], "291");
    assert_eq!(f[1], "XCH");
    assert_eq!(f[2], "31");
    assert_eq!(f[3], "1");
    assert_eq!(f[19], "9");
    assert_eq!(f[20], "2");
    assert_eq!(&f[21..24], ["1", "2", "3"]);
    assert_eq!(f[24], "1");
}

#[test]
fn two_healthy_machines_agree_and_halt() {
    let (mut a, mut b) = (MiniCpu::new("a"), MiniCpu::new("b"));
    match agree(&mut a, &mut b, &ADD_PROGRAM, 100) {
        Verdict::Agree(run) => {
            assert_eq!(run.steps, 7);
            assert_eq!(run.termination, Termination::Halted);
            assert_eq!(run.final_state.regs[2], 9);
            assert_eq!(run.final_state.regs[3], 2);
            assert_eq!(run.oracles, ["a", "b"]);
            assert!(run.require_halted().is_ok());
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn a_bound_shorter_than_the_program_stops_at_the_bound() {
    let (mut a, mut b) = (MiniCpu::new("a"), MiniCpu::new("b"));
    let Verdict::Agree(run) = agree(&mut a, &mut b, &ADD_PROGRAM, 3) else {
        panic!("should agree")
    };
    assert_eq!(run.steps, 3);
    assert_eq!(run.termination, Termination::BoundReached);
    assert_eq!(
        run.require_halted(),
        Err(LockstepError::DidNotHalt { steps: 3 })
    );
}

#[test]
fn a_fault_in_one_field_is_reported_with_the_odd_one_out() {
    // Three oracles; the third lies about R5 from step 2.
    let mut a = Script::halts_at("a", 3);
    let mut b = Script::halts_at("b", 3);
    let mut c = Script::new(
        "c",
        Box::new(|n| {
            let mut st = ArchState {
                halted: n == 3,
                pc: n as u16,
                ..ArchState::default()
            };
            if n >= 2 {
                st.regs[5] = 7;
            }
            Ok(((n - 1) as u16, "NOP".into(), st))
        }),
    );
    let v = run_lockstep(&mut [&mut a, &mut b, &mut c], &[0], 10).unwrap();
    let Verdict::Diverged(d) = v else { panic!() };
    assert_eq!(d.step, 2);
    assert_eq!(d.disagreeing, ["c"]);
    assert_eq!(d.fields.len(), 1);
    assert_eq!(d.fields[0].field, "r5");
    assert_eq!(d.fields[0].values, ["0", "0", "7"]);
    // History: reset row + steps 1 and 2, for each oracle.
    assert_eq!(d.history.len(), 3);
    assert_eq!(d.history[0].last.len(), 3);
    let text = d.to_string();
    assert!(text.contains("divergence at step 2"));
    assert!(text.contains("r5"));
    assert!(matches!(
        Verdict::Diverged(d).into_agreement(),
        Err(LockstepError::Diverged(_))
    ));
}

#[test]
fn history_keeps_only_the_last_five_rows() {
    let mut a = Script::idle("a");
    let mut b = Script::new(
        "b",
        Box::new(|n| {
            let mut st = ArchState::default();
            if n == 9 {
                st.acc = 1;
            }
            Ok(((n) as u16, "NOP".into(), st))
        }),
    );
    // `a` reports pc_before = n, `b` the same, so the only difference is at step 9.
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 50).unwrap() else {
        panic!()
    };
    assert_eq!(d.step, 9);
    assert_eq!(HISTORY_DEPTH, 5);
    for h in &d.history {
        assert_eq!(h.last.len(), 5);
        assert_eq!(h.last[0].step, 5);
        assert_eq!(h.last[4].step, 9);
    }
}

#[test]
fn bad_reset_state_is_a_step_zero_divergence() {
    let mut a = Script::idle("a");
    let mut b = Script::idle("b");
    b.reset_state.acc = 3;
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 5).unwrap() else {
        panic!()
    };
    assert_eq!(d.step, 0);
    assert_eq!(d.fields[0].field, "acc");
}

#[test]
fn final_pc_disagreement_is_caught_at_termination() {
    // Both halt at step 2 with identical tuples, but `b` ends with a different PC.
    let mk = |pc_end: u16| {
        Script::new(
            "x",
            Box::new(move |n| {
                let st = ArchState {
                    halted: n == 2,
                    pc: if n == 2 { pc_end } else { 1 },
                    ..ArchState::default()
                };
                Ok(((n - 1) as u16, "NOP".into(), st))
            }),
        )
    };
    let (mut a, mut b) = (mk(2), mk(9));
    b.name = "y".into();
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap() else {
        panic!()
    };
    assert_eq!(d.fields[0].field, "pc");
    assert_eq!(d.fields[0].values, ["2", "9"]);
    assert_eq!(d.step, 2);
}

#[test]
fn one_oracle_failing_a_step_is_a_divergence_not_a_panic() {
    let mut a = Script::halts_at("a", 3);
    let mut b = Script::new(
        "b",
        Box::new(|_| Err("boom\u{7}\nforged: line".to_string())),
    );
    let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap() else {
        panic!()
    };
    assert_eq!(d.step, 1);
    assert_eq!(d.fields[0].field, "step");
    assert_eq!(d.fields[0].values[0], "ok");
    assert!(d.fields[0].values[1].starts_with("error: boom"));
    assert!(
        !d.fields[0].values[1].contains('\n'),
        "control chars stripped"
    );
    assert_eq!(d.disagreeing, ["b"]);
}

#[test]
fn every_oracle_failing_the_same_step_is_a_harness_error() {
    let mut a = MiniCpu::new("a");
    let mut b = MiniCpu::new("b");
    let err = run_lockstep(&mut [&mut a, &mut b], &[0xFF], 10).unwrap_err();
    let LockstepError::AllOraclesFailed { step, errors } = &err else {
        panic!("{err:?}")
    };
    assert_eq!(*step, 1);
    assert_eq!(errors.len(), 2);
    assert!(err.to_string().contains("every oracle failed step 1"));
}

#[test]
fn load_and_state_failures_name_the_oracle() {
    let mut a = Script::idle("a");
    let mut b = Script::idle("b");
    b.fail_load = true;
    let e = run_lockstep(&mut [&mut a, &mut b], &[0], 5).unwrap_err();
    assert_eq!(
        e,
        LockstepError::Load {
            oracle: "b".into(),
            message: "scripted load failure".into()
        }
    );
    assert!(e.to_string().contains("b refused the program"));

    let mut a = Script::idle("a");
    let mut b = Script::idle("b");
    b.fail_state_after = Some(0);
    let e = run_lockstep(&mut [&mut a, &mut b], &[0], 5).unwrap_err();
    assert!(matches!(e, LockstepError::State { ref oracle, .. } if oracle == "b"));
    assert!(e.to_string().contains("could not report its state"));

    // ... and failing later, after the first step.
    let mut a = Script::idle("a");
    let mut b = Script::idle("b");
    b.fail_state_after = Some(1);
    let e = run_lockstep(&mut [&mut a, &mut b], &[0], 5).unwrap_err();
    assert!(matches!(e, LockstepError::State { .. }));
}

#[test]
fn already_halted_after_load_runs_zero_steps() {
    let mut a = Script::idle("a");
    let mut b = Script::idle("b");
    a.reset_state.halted = true;
    b.reset_state.halted = true;
    let Verdict::Agree(run) = run_lockstep(&mut [&mut a, &mut b], &[0], 5).unwrap() else {
        panic!()
    };
    assert_eq!(run.steps, 0);
    assert_eq!(run.termination, Termination::Halted);
}

#[test]
fn error_display_covers_every_variant() {
    let all = [
        LockstepError::TooFewOracles { given: 1 },
        LockstepError::TooManyOracles { given: 9, max: 8 },
        LockstepError::ZeroStepBound,
        LockstepError::StepBoundTooLarge { given: 5, max: 4 },
        LockstepError::EmptyProgram,
        LockstepError::ProgramTooLarge {
            len: 5000,
            max: 4096,
        },
    ];
    for e in all {
        assert!(!e.to_string().is_empty());
    }
    let err: Box<dyn std::error::Error> = Box::new(cpu_lockstep::OracleError::new("x"));
    assert_eq!(err.to_string(), "x");
}

#[test]
fn stack_pointer_and_stack_slot_differences_are_each_detected() {
    for (ptr, slot, field) in [(1u8, 0u16, "stack_ptr"), (0, 5, "stack1")] {
        let mut a = Script::halts_at("a", 3);
        let mut b = Script::new(
            "b",
            Box::new(move |n| {
                let mut st = ArchState {
                    halted: n == 3,
                    pc: n as u16,
                    stack_ptr: ptr,
                    ..ArchState::default()
                };
                st.stack[1] = slot;
                Ok(((n - 1) as u16, "NOP".into(), st))
            }),
        );
        let Verdict::Diverged(d) = run_lockstep(&mut [&mut a, &mut b], &[0], 10).unwrap() else {
            panic!()
        };
        assert_eq!((d.step, d.fields[0].field.as_str()), (1, field));
    }
}

#[test]
fn require_halted_display_and_into_agreement_ok_path() {
    let (mut a, mut b) = (MiniCpu::new("a"), MiniCpu::new("b"));
    let v = agree(&mut a, &mut b, &ADD_PROGRAM, 100);
    let run = v.into_agreement().unwrap();
    assert_eq!(run.steps, 7);
    assert_eq!(
        LockstepError::DidNotHalt { steps: 9 }.to_string(),
        "did not halt within 9 steps"
    );
}
