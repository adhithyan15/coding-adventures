//! A predicate that answers differently from call to call reaches the defensive branches that
//! guard against the symbolic and concrete forms of a claim drifting apart. Real claims are
//! written once against `BvDomain`, so these checks never fire for them; the tests prove the
//! guards are live (an internal error or HW10, never a pass).

mod common;
use common::*;
use hw_proof::{prove, BvDomain, Claim, Code, Failure, Kind, Limits, Pred, SpecIo, SpecOut};
use std::cell::Cell;

#[derive(Clone, Copy, Debug)]
enum Mode {
    False,
    Wide,
    Fault,
}

/// True for the first `after` calls, then misbehaves as `mode`.
struct Flaky {
    calls: Cell<u32>,
    after: u32,
    mode: Mode,
}

impl Flaky {
    fn new(after: u32, mode: Mode) -> Flaky {
        Flaky {
            calls: Cell::new(0),
            after,
            mode,
        }
    }
}

impl Pred for Flaky {
    fn eval<D: BvDomain>(&self, d: &mut D, _io: &SpecIo<D::V>) -> D::V {
        let n = self.calls.get();
        self.calls.set(n + 1);
        if n < self.after {
            return d.constant(1, 1);
        }
        match self.mode {
            Mode::False => d.constant(1, 0),
            Mode::Wide => d.constant(2, 3),
            Mode::Fault => {
                let a = d.constant(1, 1);
                let b = d.constant(2, 1);
                d.add(&a, &b)
            }
        }
    }
}

fn run(after: u32, mode: Mode, bug: bool) -> Result<hw_proof::Report, Failure> {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug };
    let p = Flaky::new(after, mode);
    let claim = Claim::comb("gate/t/flaky", "s", &spec).with_env("flaky", &p);
    prove(&claim, &net, &Limits::default())
}

/// The message of the failure of `run`, with its code.
fn fail(after: u32, mode: Mode, bug: bool) -> (Option<Code>, String) {
    let e = run(after, mode, bug).unwrap_err();
    (e.code(), e.to_string())
}

// The thresholds below count calls of the predicate: one symbolic build, then the concrete
// evaluations in the order non-vacuity, replay, enumeration, controls. They are deterministic;
// if the pipeline's call order changes, these numbers move with it, and the message checks
// say which guard each one is meant to reach.

#[test]
fn a_non_vacuity_model_that_fails_the_concrete_replay_is_an_internal_error() {
    let (code, msg) = fail(1, Mode::False, false);
    assert_eq!(code, None);
    assert!(msg.contains("non-vacuity model does not satisfy"), "{msg}");
}

#[test]
fn a_sat_model_that_violates_the_concrete_constraint_is_an_internal_error() {
    let (code, msg) = fail(2, Mode::False, true);
    assert_eq!(code, None);
    assert!(
        msg.contains("violates the claim's own constraints"),
        "{msg}"
    );
}

#[test]
fn a_constraint_that_drifts_after_the_proof_cannot_produce_a_pass() {
    // The proof itself is UNSAT; the drift shows up in the controls. Every drift is a refusal.
    for after in 3..30 {
        let r = run(after, Mode::False, false);
        if let Err(e) = r {
            assert!(
                matches!(e.code(), Some(Code::Hw06 | Code::Hw08)),
                "after {after}: {e}"
            );
        }
    }
    let (code, msg) = fail(11, Mode::False, false);
    assert_eq!(code, Some(Code::Hw06));
    assert!(msg.contains("violates the constraints"), "{msg}");
    let (code, msg) = fail(18, Mode::False, false);
    assert_eq!(code, Some(Code::Hw08));
    assert!(msg.contains("calibration"), "{msg}");
    let (code, msg) = fail(12, Mode::False, false);
    assert_eq!(code, Some(Code::Hw06));
    assert!(msg.contains("UNSAT"), "{msg}");
}

#[test]
fn a_constraint_of_the_wrong_width_or_that_faults_is_hw10() {
    for mode in [Mode::Wide, Mode::Fault] {
        let (code, msg) = fail(1, mode, false);
        assert_eq!(code, Some(Code::Hw10), "{msg}");
    }
    let (_, msg) = fail(1, Mode::Wide, false);
    assert!(msg.contains("2 bits wide"), "{msg}");
    let (_, msg) = fail(1, Mode::Fault, false);
    assert!(msg.contains("misused"), "{msg}");
}

#[test]
fn a_constraint_that_always_holds_is_a_pass_and_the_budget_zero_is_no_verdict() {
    assert!(run(u32::MAX, Mode::False, false).is_ok());
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let p = Flaky::new(u32::MAX, Mode::False);
    let claim = Claim::comb("gate/t/flaky", "s", &spec).with_env("flaky", &p);
    let l = Limits {
        max_conflicts: 0,
        ..Limits::default()
    };
    assert_eq!(
        prove(&claim, &net, &l).unwrap_err().code(),
        Some(Code::Hw05)
    );
}

/// A specification whose concrete form misuses an operation although its symbolic form is fine.
#[test]
fn a_concrete_form_that_faults_is_hw10() {
    let net = xor2();
    let make = |wide: bool| {
        Claim::from_parts(
            Kind::Comb,
            "gate/t/drift",
            "s",
            |d, io| {
                let y = d.xor(&io.inputs[0], &io.inputs[1]);
                SpecOut {
                    outputs: vec![y],
                    next: None,
                }
            },
            move |d, io| {
                let y = d.xor(&io.inputs[0], &io.inputs[1]);
                let y = if wide {
                    d.constant(2, 0)
                } else {
                    let two = d.constant(2, 0);
                    d.add(&y, &two)
                };
                SpecOut {
                    outputs: vec![y],
                    next: None,
                }
            },
        )
    };
    for wide in [false, true] {
        let e = prove(&make(wide), &net, &Limits::default()).unwrap_err();
        assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    }
}
