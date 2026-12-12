//! Enumeration (VER18 2.2, 5.1, 7.4): exact counts, the `full` rule, word boundaries.

mod common;
use common::*;
use hnl_aig::import;
use hnl_flat::{Cell, CellKind, FlatNetlist, InputPort, OutputPort};
use hw_proof::mutate::{apply, catalogue};
use hw_proof::{BvDomain, Claim, Code, Limits, Pred, Spec, SpecIo, SpecOut};

/// The number of patterns on which the adder netlist is wrong, by brute force through the AIG
/// evaluator and native integers (no crate code in the loop).
fn brute_failing(net: &FlatNetlist, w: usize) -> u64 {
    let mut n = 0;
    for p in 0..(1u64 << (2 * w + 1)) {
        let i: Vec<bool> = (0..2 * w + 1).map(|k| (p >> k) & 1 == 1).collect();
        let want = field(&i, 0, w) + field(&i, w, w) + field(&i, 2 * w, 1);
        let o = impl_outputs(net, &i, &[]);
        if field(&o, 0, w) != want & ((1 << w) - 1) || field(&o, w, 1) != want >> w {
            n += 1;
        }
    }
    n
}

#[test]
fn the_failing_count_is_exact_across_word_boundaries() {
    // w = 1..=5 gives 3, 5, 7, 9, 11 input bits: below, at and above one 64-lane word.
    for w in 1..=5usize {
        let net = adder(w);
        let spec = AdderSpec { w, bug: false };
        let claim = Claim::comb("gate/t/a", "s", &spec);
        let cut = import(&net).unwrap();
        let ok = enumerate(&claim, &cut, 30, None, None).unwrap();
        assert_eq!(
            (ok.cases, ok.failing, ok.first_failing, ok.probe_failing),
            (1 << (2 * w + 1), 0, None, None)
        );
        for m in catalogue(&net, 256).iter().take(12) {
            let mutant = apply(&net, m).unwrap();
            let truth = brute_failing(&mutant, w);
            let cut = import(&mutant).unwrap();
            let r = enumerate(&claim, &cut, 30, None, None).unwrap();
            assert_eq!(r.failing, truth, "w{w} {m:?}");
            assert_eq!(r.first_failing.is_some(), truth > 0);
            if let Some(p) = r.first_failing {
                let probed = enumerate(&claim, &cut, 30, None, Some(p)).unwrap();
                assert_eq!(
                    probed.probe_failing,
                    Some(true),
                    "the first failing pattern is failing"
                );
            }
        }
    }
}

#[test]
fn a_probe_of_a_passing_pattern_reports_not_failing() {
    let net = adder(2);
    let m = catalogue(&net, 256).remove(0);
    let mutant = apply(&net, &m).unwrap();
    let spec = AdderSpec { w: 2, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec);
    let cut = import(&mutant).unwrap();
    let all = enumerate(&claim, &cut, 30, None, None).unwrap();
    assert!(all.failing > 0 && all.failing < 32);
    let passing = (0..32u64)
        .find(|&p| {
            enumerate(&claim, &cut, 30, None, Some(p))
                .unwrap()
                .probe_failing
                == Some(false)
        })
        .expect("some pattern passes");
    assert_ne!(Some(passing), all.first_failing);
}

#[test]
fn the_domain_is_full_only_without_constraints_and_dropping_a_pattern_changes_it() {
    /// Excludes exactly one pattern of the 5-bit domain: a = 3, b = 3, cin = 1.
    struct NotThatOne;
    impl Pred for NotThatOne {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            let a = d.constant(2, 3);
            let ea = d.eq(&io.inputs[0], &a);
            let eb = d.eq(&io.inputs[1], &a);
            let one = d.constant(1, 1);
            let ec = d.eq(&io.inputs[2], &one);
            let ab = d.and(&ea, &eb);
            let all = d.and(&ab, &ec);
            d.not(&all)
        }
    }
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let full = prove(
        &Claim::comb("gate/t/a", "s", &spec).with_native(adder_native(2)),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(full.rows[1].domain, "full");
    assert_eq!(full.rows[1].cases, Some(32));
    let env = NotThatOne;
    let one_less = Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/env-drop-one", &env);
    let r = prove(&one_less, &net, &Limits::default()).unwrap();
    assert_eq!(r.rows[1].domain, "restricted:gate/t/env-drop-one");
    assert_eq!(r.rows[1].label, hw_proof::labels::LABEL_ENUM_RESTRICTED);
    assert_eq!(full.rows[1].label, hw_proof::labels::LABEL_ENUM_FULL);
    assert_ne!(full.rows[1].domain, r.rows[1].domain);
    assert_eq!(hw_proof::rung_of(&r.rows[1]), hw_proof::Rung::Tested);
}

#[test]
fn a_constraint_hides_failures_outside_it_and_enumeration_agrees_with_sat() {
    // The mutant is wrong only where the environment is false: both engines must say "holds".
    // Env(i) = (cin == 0); mutate the carry-in's contribution so only cin = 1 fails.
    struct CinZero;
    impl Pred for CinZero {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
            d.not(&io.inputs[2])
        }
    }
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let env = CinZero;
    // The first catalogue mutation that is wrong only on cin = 1 patterns.
    let cut0 = import(&net).unwrap();
    let plain = Claim::comb("gate/t/a", "s", &spec);
    let hidden = catalogue(&net, 256).into_iter().find(|m| {
        let mutant = apply(&net, m).unwrap();
        let cut = import(&mutant).unwrap();
        let all = enumerate(&plain, &cut, 30, None, None).unwrap();
        let restricted = Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/e", &env);
        let some = enumerate(&restricted, &cut, 30, None, None).unwrap();
        all.failing > 0 && some.failing == 0
    });
    let _ = cut0;
    {
        let m = hidden.expect("some mutation is wrong only where cin = 1");
        let mutant = apply(&net, &m).unwrap();
        let claim = Claim::comb("gate/t/a", "s", &spec).with_env("gate/t/e", &env);
        // Under the environment the mutant is correct, so the claim holds (and the engine
        // still finds its own control: that is a different mutation).
        let r = prove(&claim, &mutant, &Limits::default());
        assert!(
            r.is_ok() || r.as_ref().unwrap_err().code() == Some(Code::Hw06),
            "{r:?}"
        );
        // Without the environment it is a counterexample.
        assert_eq!(
            prove(&plain, &mutant, &Limits::default())
                .unwrap_err()
                .code(),
            Some(Code::Hw03)
        );
    }
}

/// A design with no inputs at all: `y = BUF(1)`.
fn constant_design() -> FlatNetlist {
    FlatNetlist {
        top: "k".to_string(),
        inputs: vec![],
        outputs: vec![OutputPort {
            name: "y".to_string(),
            bits: vec![2],
        }],
        flops: vec![],
        cells: vec![Cell {
            kind: CellKind::Buf,
            ins: vec![1],
        }],
        symbols: vec![],
    }
}

struct One;
impl Spec for One {
    fn eval<D: BvDomain>(&self, d: &mut D, _: &SpecIo<D::V>) -> SpecOut<D::V> {
        SpecOut {
            outputs: vec![d.constant(1, 1)],
            next: None,
        }
    }
}

#[test]
fn a_design_with_no_input_bits_has_exactly_one_case() {
    let net = constant_design();
    let r = prove(
        &Claim::comb("gate/t/k", "s", &One).with_native(|_| hw_proof::NativeOut {
            outputs: vec![1],
            next: 0,
        }),
        &net,
        &Limits::default(),
    )
    .unwrap();
    assert_eq!(r.rows[1].cases, Some(1));
    assert_eq!(r.rows[1].domain, "full");
    assert_eq!(r.calibration.unwrap().cases, 1);
    let cut = import(&net).unwrap();
    let e = enumerate(&Claim::comb("gate/t/k", "s", &One), &cut, 30, None, Some(0)).unwrap();
    assert_eq!((e.cases, e.failing, e.probe_failing), (1, 0, Some(false)));
}

#[test]
fn enumeration_refuses_what_it_was_not_asked_to_cover() {
    let net = adder(4);
    let spec = AdderSpec { w: 4, bug: false };
    let claim = Claim::comb("gate/t/a", "s", &spec);
    let cut = import(&net).unwrap();
    for bits in [8, 0] {
        assert_eq!(
            enumerate(&claim, &cut, bits, None, None)
                .unwrap_err()
                .code(),
            Some(Code::Hw01)
        );
    }
    // A bound above the format's 30 is refused even when the design is tiny.
    let tiny = import(&constant_design()).unwrap();
    assert_eq!(
        enumerate(&Claim::comb("gate/t/k", "s", &One), &tiny, 31, None, None)
            .unwrap_err()
            .code(),
        Some(Code::Hw01)
    );
}

#[test]
fn the_native_form_refuses_an_output_port_wider_than_64_bits() {
    let net = FlatNetlist {
        top: "wide".to_string(),
        inputs: vec![InputPort {
            name: "a".to_string(),
            width: 1,
        }],
        outputs: vec![OutputPort {
            name: "y".to_string(),
            bits: vec![2; 65],
        }],
        flops: vec![],
        cells: vec![],
        symbols: vec![],
    };
    struct Wide;
    impl Spec for Wide {
        fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> SpecOut<D::V> {
            let a = io.inputs[0].clone();
            let mut y = a.clone();
            for _ in 0..64 {
                y = d.concat(&a, &y);
            }
            SpecOut {
                outputs: vec![y],
                next: None,
            }
        }
    }
    let native = |_: &hw_proof::NativeIo| hw_proof::NativeOut {
        outputs: vec![0],
        next: 0,
    };
    let claim = Claim::comb("gate/t/w", "s", &Wide).with_native(native);
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("at most 64 bits"));
}

#[test]
fn a_flipped_group_fails_on_every_pattern_and_skips_the_native_cross_check() {
    // The spec-side control seen by enumeration: negate one compared group of a correct claim
    // and every pattern disagrees. The native form describes the unflipped specification, so
    // it is not consulted (it would report the flip as a mismatch of the two forms).
    let net = adder(2);
    let spec = AdderSpec { w: 2, bug: false };
    let cut = import(&net).unwrap();
    for native in [false, true] {
        let claim = Claim::comb("gate/t/a", "s", &spec);
        let claim = if native {
            claim.with_native(adder_native(2))
        } else {
            claim
        };
        for group in 0..2 {
            let r = enumerate(&claim, &cut, 30, Some(group), None).unwrap();
            assert_eq!((r.patterns, r.failing), (32, 32), "group {group}");
        }
        assert_eq!(enumerate(&claim, &cut, 30, None, None).unwrap().failing, 0);
    }
}
