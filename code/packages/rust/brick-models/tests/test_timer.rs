//! The `timer` models on their own: the `BvDomain` form against the plain-integer form on every
//! state and input of the small sets, both against the countdown oracle and the closed form, every
//! wrong model different from the right one, and the parameter bounds.

use brick_models::models::timer::{
    closed_count, native, Fault, Params, TimerIn, TimerModel, TimerOracle, TimerRst,
};
use hw_proof::{BvDomain, Concrete, NativeIo, Pred, Spec, SpecIo};

fn lanes(v: u64, n: usize) -> Vec<u64> {
    (0..n).map(|k| (v >> k) & 1).collect()
}

fn word(v: &[u64]) -> u64 {
    v.iter().enumerate().map(|(k, l)| (l & 1) << k).sum()
}

fn widths(p: &Params) -> Vec<usize> {
    let w = p.cnt_w as usize;
    let mut v = vec![1, 1, 1, 1, p.ctl_bits(), 1, w];
    if p.compare {
        v.push(w);
    }
    v.push(1);
    v
}

/// `(outputs, next)` of the model.
fn run(m: &TimerModel, inputs: &[u64], state: u64) -> (Vec<u64>, u64) {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: inputs
            .iter()
            .zip(widths(&m.p))
            .map(|(&v, n)| lanes(v, n))
            .collect(),
        state: lanes(state, m.p.state_bits()),
    };
    let out = m.eval(&mut d, &io);
    assert!(d.fault().is_none(), "{:?}", d.fault());
    (
        out.outputs.iter().map(|o| word(o)).collect(),
        word(&out.next.expect("sequential")),
    )
}

/// The port values of the number `x`, spread over the input ports (`clk` stays 0).
fn spread(p: &Params, x: u64) -> Vec<u64> {
    let mut rest = x;
    let mut out = vec![0u64];
    for n in widths(p).into_iter().skip(1) {
        out.push(rest & ((1 << n) - 1));
        rest >>= n;
    }
    out
}

fn params(cnt_w: u64, pre_w: u64, compare: bool, reload: bool) -> Params {
    Params {
        cnt_w,
        pre_w,
        compare,
        reload,
    }
}

fn small_sets() -> Vec<Params> {
    vec![
        params(1, 0, false, false),
        params(2, 1, true, false),
        params(2, 2, true, true),
        params(3, 0, true, true),
    ]
}

#[test]
fn the_two_forms_agree_on_every_state_and_input() {
    for p in small_sets() {
        let m = TimerModel::new(p);
        let f = native(p);
        let in_bits: usize = widths(&p).iter().skip(1).sum();
        for state in 0..(1u64 << p.state_bits()) {
            for x in 0..(1u64 << in_bits) {
                let inputs = spread(&p, x);
                let n = f(&NativeIo {
                    inputs: inputs.clone(),
                    state,
                });
                assert_eq!((n.outputs, n.next), run(&m, &inputs, state), "{p:?} {x}");
            }
        }
    }
}

/// A small deterministic generator (xorshift): the same stream on every run.
fn stream(mut seed: u64) -> impl FnMut() -> u64 {
    move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    }
}

fn random_input(p: &Params, r: u64) -> TimerIn {
    TimerIn {
        rst: r.is_multiple_of(97),
        en: (r >> 8) & 7 != 0,
        wr_ctl: (r >> 11) & 15 == 0,
        ctl_d: (r >> 15) & ((1 << p.ctl_bits()) - 1) | ((r >> 40) & 1),
        wr_cnt: (r >> 17) & 15 == 0,
        wdata: (r >> 21) & ((1 << p.cnt_w) - 1),
        cmp: (r >> 29) & 3,
        clear_flag: (r >> 37) & 3 == 0,
    }
}

fn ports(p: &Params, i: &TimerIn) -> Vec<u64> {
    let mut v = vec![
        0,
        u64::from(i.rst),
        u64::from(i.en),
        u64::from(i.wr_ctl),
        i.ctl_d,
        u64::from(i.wr_cnt),
        i.wdata,
    ];
    if p.compare {
        v.push(i.cmp);
    }
    v.push(u64::from(i.clear_flag));
    v
}

#[test]
fn the_machine_agrees_with_the_countdown_oracle_on_random_streams() {
    for p in [
        params(2, 1, true, true),
        params(4, 2, true, true),
        params(3, 0, false, false),
        params(8, 4, true, true),
    ] {
        let m = TimerModel::new(p);
        let mut next = stream(0x9e37_79b9_7f4a_7c15);
        let mut oracle = TimerOracle::new(p);
        let mut state = 0;
        for t in 0..20_000 {
            let mut i = random_input(&p, next());
            i.cmp &= (1 << p.cnt_w) - 1;
            let (out, s) = run(&m, &ports(&p, &i), state);
            let pins = oracle.pins(&i);
            let mut want = vec![pins.cnt, u64::from(pins.overflow)];
            if p.compare {
                want.push(u64::from(pins.matched));
            }
            want.push(u64::from(pins.flag));
            assert_eq!(out, want, "{p:?} clock {t} {i:?}");
            oracle.clock(&i);
            state = s;
        }
    }
}

#[test]
fn set_beats_clear_and_the_write_beats_the_count() {
    let p = params(2, 0, true, true);
    let m = TimerModel::new(p);
    // enabled, cnt at all ones, flag down: a tick with clear_flag high still sets the flag
    let state = 1 | (3 << 2);
    let i = TimerIn {
        en: true,
        cmp: 1,
        clear_flag: true,
        ..TimerIn::default()
    };
    let (out, next) = run(&m, &ports(&p, &i), state);
    assert_eq!(out, [3, 1, 0, 0]);
    assert_eq!(next >> 4, 1, "the overflow is not lost");
    // the same clock with a write: wdata wins and there is no event
    let i = TimerIn {
        wr_cnt: true,
        wdata: 2,
        ..i
    };
    let (out, next) = run(&m, &ports(&p, &i), state);
    assert_eq!(out, [3, 0, 0, 0]);
    assert_eq!(next, 1 | (2 << 2));
}

#[test]
fn the_closed_form_matches_the_machine() {
    for p in [
        params(1, 0, true, true),
        params(3, 2, true, true),
        params(3, 1, false, false),
    ] {
        let m = TimerModel::new(p);
        let cmps = if p.compare { 1u64 << p.cnt_w } else { 1 };
        for mode in [false, true] {
            for cmp in 0..cmps {
                let ctl = 1 | (u64::from(mode && p.reload) << 1);
                let mut state = ctl;
                let i = TimerIn {
                    en: true,
                    cmp,
                    ..TimerIn::default()
                };
                for t in 0..80u64 {
                    let (out, next) = run(&m, &ports(&p, &i), state);
                    let (cnt, flag) = closed_count(p, mode, cmp, t);
                    assert_eq!(out[0], cnt, "{p:?} mode={mode} cmp={cmp} t={t}");
                    assert_eq!(*out.last().unwrap(), u64::from(flag), "flag t={t}");
                    state = next;
                }
            }
        }
    }
}

#[test]
fn every_wrong_model_differs_from_the_right_one() {
    let p = params(2, 2, true, true);
    let right = TimerModel::new(p);
    let in_bits: usize = widths(&p).iter().skip(1).sum();
    for fault in [
        Fault::TerminalOffByOne,
        Fault::FlagNotSticky,
        Fault::PrescalerEarly,
        Fault::ClearBeatsSet,
        Fault::WriteAndIncrement,
        Fault::EnableIgnored,
        Fault::ReloadMissing,
        Fault::Saturates,
        Fault::ResetNotZero,
    ] {
        let wrong = TimerModel::wrong(p, fault);
        let found = (0..(1u64 << p.state_bits())).any(|state| {
            (0..(1u64 << in_bits)).any(|x| {
                let inputs = spread(&p, x);
                run(&wrong, &inputs, state) != run(&right, &inputs, state)
            })
        });
        assert!(found, "{fault:?}");
    }
}

#[test]
fn the_reset_predicate_is_the_rst_port() {
    let mut d = Concrete::new();
    let io = SpecIo {
        inputs: vec![vec![0], vec![1]],
        state: vec![0],
    };
    assert_eq!(TimerRst.eval(&mut d, &io), vec![1]);
}

#[test]
fn parameter_bounds_are_total() {
    assert!(params(16, 16, true, true).check().is_ok());
    for bad in [
        params(0, 0, false, false),
        params(17, 0, false, false),
        params(1, 17, false, false),
        params(1, u64::MAX, false, false),
        params(u64::MAX, 0, false, false),
        params(4, 0, false, true),
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
        assert!(std::panic::catch_unwind(|| bad.state_bits()).is_err());
        assert!(std::panic::catch_unwind(|| TimerModel::new(bad)).is_err());
        assert!(std::panic::catch_unwind(|| native(bad)(&NativeIo {
            inputs: vec![],
            state: 0
        }))
        .is_err());
        assert!(std::panic::catch_unwind(|| TimerOracle::new(bad)).is_err());
        assert!(std::panic::catch_unwind(|| closed_count(bad, false, 0, 0)).is_err());
    }
    assert!(
        std::panic::catch_unwind(|| closed_count(params(2, 0, true, true), true, 4, 1)).is_err()
    );
    assert_eq!(params(8, 4, true, true).state_bits(), 15);
}

#[test]
fn the_spec_machine_alone_runs_free_like_the_closed_form() {
    for (cnt_w, pre_w, compare, reload) in [
        (2, 0, true, true),
        (3, 1, true, false),
        (2, 2, false, false),
    ] {
        let p = Params {
            cnt_w,
            pre_w,
            compare,
            reload,
        };
        let (runs, clocks) = brick_models::models::timer::check_free_running(p).unwrap();
        // one run per mode, compare value and clear_flag level
        let modes = 1 + u64::from(reload);
        let cmps = if compare { 1 << cnt_w } else { 1 };
        assert_eq!(runs, modes * cmps * 2);
        assert_eq!(clocks, runs * (2 * (1 << (cnt_w + pre_w)) + 3));
    }
}
