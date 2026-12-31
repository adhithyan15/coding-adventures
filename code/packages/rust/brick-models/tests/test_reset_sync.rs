//! The `reset-sync` model on its own: the `BvDomain` form against the native form on every state
//! and input, both against the closed form over a recorded history, every wrong model different
//! from the right one, and the parameter bounds.

use brick_models::models::reset_sync::{
    native, released, Fault, Params, ResetModel, ResetRst, MAX_STAGES, MIN_STAGES,
};
use hw_proof::{BvDomain, Concrete, NativeIo, Pred, Spec, SpecIo};

fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

/// `(rst_out, next)` of the model in `state` with this `rst_in`.
fn run(m: &ResetModel, rst: u64, state: u64) -> (u64, u64) {
    let mut d = Concrete::new();
    let n = m.p.state_bits();
    let io = SpecIo {
        inputs: vec![vec![0], vec![rst]],
        state: lanes(state, n),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none());
    assert_eq!(out.outputs.len(), 1);
    (word(&out.outputs[0]), word(&out.next.expect("sequential")))
}

fn sizes() -> std::ops::RangeInclusive<u64> {
    MIN_STAGES..=MAX_STAGES
}

#[test]
fn the_two_forms_agree_on_every_state_and_input() {
    for stages in sizes() {
        let p = Params { stages };
        let m = ResetModel::new(p);
        let f = native(p);
        for state in 0..(1u64 << stages) {
            for rst in 0..2u64 {
                let out = f(&NativeIo {
                    inputs: vec![0, rst],
                    state,
                });
                assert_eq!((out.outputs[0], out.next), run(&m, rst, state));
                assert!(out.next < (1 << stages));
            }
        }
    }
}

#[test]
fn assert_is_immediate_and_release_takes_exactly_stages_edges() {
    for stages in sizes() {
        let m = ResetModel::new(Params { stages });
        for state in 0..(1u64 << stages) {
            // assert: the output is high in the same clock, from every state
            let (q, mut s) = run(&m, 1, state);
            assert_eq!(q, 1);
            assert_eq!(s, 0);
            // release: high for `stages` more clocks, then low
            for k in 0..stages {
                let (q, next) = run(&m, 0, s);
                assert_eq!(q, 1, "stages={stages} k={k}");
                s = next;
            }
            assert_eq!(run(&m, 0, s), (0, (1 << stages) - 1));
        }
    }
}

#[test]
fn the_machine_matches_the_closed_form_over_every_history() {
    for stages in [2u64, 3, 4] {
        let p = Params { stages };
        let m = ResetModel::new(p);
        let len = 2 * stages as usize + 3;
        for code in 0..(1u64 << len) {
            let history: Vec<bool> = (0..len).map(|t| (code >> t) & 1 == 1).collect();
            let mut state = 0;
            for t in 0..len {
                let (q, next) = run(&m, u64::from(history[t]), state);
                assert_eq!(
                    released(&history, p, t),
                    Some(q == 1),
                    "stages={stages} history={code:b} t={t}"
                );
                state = next;
            }
            assert_eq!(released(&history, p, len), None);
        }
    }
}

#[test]
fn every_wrong_model_differs_from_the_right_one_at_every_size() {
    for stages in sizes() {
        let p = Params { stages };
        let good = ResetModel::new(p);
        for fault in [
            Fault::ReleaseAsync,
            Fault::StageShort,
            Fault::PolarityInverted,
            Fault::AssertSync,
            Fault::ResetMissing,
        ] {
            let bad = ResetModel::wrong(p, fault);
            let differs =
                (0..(1u64 << stages)).any(|s| (0..2).any(|r| run(&good, r, s) != run(&bad, r, s)));
            assert!(differs, "{fault:?} stages={stages}");
        }
    }
}

#[test]
fn the_reset_predicate_is_the_reset_input() {
    let io = SpecIo {
        inputs: vec![vec![0u64], vec![1u64]],
        state: vec![0u64; 2],
    };
    let mut d = Concrete::new();
    assert_eq!(ResetRst.eval(&mut d, &io), vec![1]);
}

#[test]
fn parameters_out_of_range_are_refused_in_release_builds_too() {
    // Run under `--release` as well: these are `assert!`s.
    for stages in [0, 1, MAX_STAGES + 1, 64, 65, u64::MAX] {
        let p = Params { stages };
        assert!(p.check().is_err(), "{stages}");
        assert!(std::panic::catch_unwind(|| ResetModel::new(p)).is_err());
        assert!(std::panic::catch_unwind(|| {
            let _ = native(p);
        })
        .is_err());
        assert!(std::panic::catch_unwind(|| released(&[true], p, 0)).is_err());
    }
}
