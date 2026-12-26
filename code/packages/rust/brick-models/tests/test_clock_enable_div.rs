//! The `clock-enable-div` models on their own: the `BvDomain` form against the plain-integer form
//! on every state and input, both against the timestamp oracle and the closed form, the invariant,
//! every wrong model different from the right one, and the parameter bounds.

use brick_models::models::clock_enable_div::{
    closed_tick, native, DivInRange, DivModel, DivOracle, DivRst, Fault, Params,
};
use hw_proof::{BvDomain, Concrete, NativeIo, Pred, Spec, SpecIo};

fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

fn io(p: Params, rst: u64, div: u64, state: u64) -> SpecIo<Vec<u64>> {
    let w = p.div_w as usize;
    SpecIo {
        inputs: vec![vec![0], vec![rst], lanes(div, w)],
        state: lanes(state, w),
    }
}

/// `(tick, next)` of the model.
fn run(m: &DivModel, rst: u64, div: u64, state: u64) -> (u64, u64) {
    let mut d = Concrete::new();
    let out = m.eval(&mut d, &io(m.p, rst, div, state));
    assert!(d.fault().is_none(), "{:?}", d.fault());
    (word(&out.outputs[0]), word(&out.next.expect("sequential")))
}

fn holds(p: Params, state: u64) -> u64 {
    let mut d = Concrete::new();
    word(&DivInRange { p }.eval(&mut d, &io(p, 0, 0, state)))
}

#[test]
fn the_two_forms_agree_on_every_state_and_input_and_keep_the_invariant() {
    for div_w in 1..=5 {
        let p = Params { div_w };
        let m = DivModel::new(p);
        let f = native(p);
        for state in 0..(1u64 << div_w) {
            assert_eq!(holds(p, state), u64::from(state != (1 << div_w) - 1));
            for div in 0..(1u64 << div_w) {
                for rst in 0..2u64 {
                    let n = f(&NativeIo {
                        inputs: vec![0, rst, div],
                        state,
                    });
                    assert_eq!((n.outputs[0], n.next), run(&m, rst, div, state));
                    // inductive: from a state in range, any div leads to a state in range
                    if holds(p, state) == 1 {
                        assert_eq!(holds(p, n.next), 1, "{div_w} {state} {div}");
                    }
                }
            }
        }
    }
}

#[test]
fn a_held_divisor_pulses_every_div_clocks() {
    for div_w in 1..=5 {
        let p = Params { div_w };
        let m = DivModel::new(p);
        for div in 0..(1u64 << div_w) {
            let mut state = 0;
            for t in 0..4 * (div + 1) {
                let (tick, next) = run(&m, 0, div, state);
                assert_eq!(tick, u64::from(closed_tick(div, t)), "div={div} t={t}");
                assert!(div == 0 || next < div, "count below a held div");
                state = next;
            }
        }
    }
}

#[test]
fn the_machine_agrees_with_the_timestamp_oracle_on_random_streams() {
    for div_w in [3u64, 4, 16] {
        let p = Params { div_w };
        let m = DivModel::new(p);
        let mut oracle = DivOracle::new(p);
        let mut state = 0;
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut div = 3;
        for t in 0..20_000 {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            if seed.is_multiple_of(11) {
                div = (seed >> 20) % 9;
            }
            let rst = seed.is_multiple_of(101);
            let (tick, next) = run(&m, u64::from(rst), div, state);
            assert_eq!(tick == 1, oracle.tick(rst, div), "{div_w} t={t} div={div}");
            oracle.clock(rst, div);
            state = next;
        }
    }
}

#[test]
fn every_wrong_model_differs_from_the_right_one() {
    // (with div_w = 1 no `div` is large enough for a two-clock pulse to differ)
    for div_w in [2u64, 3, 4] {
        let p = Params { div_w };
        let right = DivModel::new(p);
        for fault in [
            Fault::PeriodOneTooLong,
            Fault::PulseTwoWide,
            Fault::ZeroTicks,
            Fault::ReloadMissing,
            Fault::ResetNotZero,
        ] {
            let wrong = DivModel::wrong(p, fault);
            // only states the invariant allows: the wrong model must be caught there too
            let found = (0..(1u64 << div_w) - 1).any(|state| {
                (0..(1u64 << div_w)).any(|div| {
                    (0..2).any(|rst| run(&wrong, rst, div, state) != run(&right, rst, div, state))
                })
            });
            assert!(found, "{fault:?} {div_w}");
        }
    }
}

#[test]
fn the_reset_predicate_is_the_rst_port() {
    let mut d = Concrete::new();
    let p = Params { div_w: 2 };
    assert_eq!(DivRst.eval(&mut d, &io(p, 1, 0, 0)), vec![1]);
}

#[test]
fn parameter_bounds_are_total() {
    for div_w in [0, 17, 64, u64::MAX] {
        let p = Params { div_w };
        assert!(p.check().is_err());
        assert!(std::panic::catch_unwind(|| p.state_bits()).is_err());
        assert!(std::panic::catch_unwind(|| DivModel::new(p)).is_err());
        assert!(std::panic::catch_unwind(|| native(p)(&NativeIo {
            inputs: vec![],
            state: 0
        }))
        .is_err());
        assert!(std::panic::catch_unwind(|| DivOracle::new(p)).is_err());
    }
    assert_eq!(Params { div_w: 16 }.state_bits(), 16);
}

#[test]
fn the_spec_machine_alone_pulses_like_the_closed_form() {
    for div_w in [1u64, 3, 5] {
        let (runs, clocks) =
            brick_models::models::clock_enable_div::check_held_divisors(Params { div_w }).unwrap();
        assert_eq!(runs, 1 << div_w);
        assert_eq!(clocks, (0..runs).map(|d| 3 * d + 3).sum::<u64>());
    }
}
