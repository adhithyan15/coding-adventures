//! **Claim code runs once per predicate per build; every other instance is derived.**
//!
//! A transition obligation needs each predicate in several places:
//!
//! ```text
//!   step_j        P(s)  as the premise          P_j(d(s,i))  as the conclusion
//!   bmc(N)        Env(i_0) .. Env(i_{N-1})      P(s_0) .. P(s_{N-1})
//! ```
//!
//! The engine used to obtain each place by **calling the claim's closure again**. A closure
//! is safe Rust with whatever state it likes, so each call was a separate statement: it could
//! answer one thing where its answer was digested (the row's `iface`) and another where it
//! was the conclusion of the proof. The conclusion was then *restated* by the claim, not
//! *derived* from the transition (VER18 6.2).
//!
//! Now every closure is called once per build, over the cut's own variables, and the other
//! places are that one graph with its variables substituted (`induct::Template`). The two
//! findings below were rows at rung `checked` before; here they are refusals, and so is every
//! predicate that is periodic in its own call count.
//!
//! A predicate can still differ **between builds** (the reference build, the solved build,
//! each control): that is caught by comparing the digest of the single instance, as before.

mod common;
use common::*;
use hnl_builder::NetlistBuilder;
use hnl_flat::FlatNetlist;
use hw_proof::{BvDomain, Claim, Code, Job, Limits, Pred, SpecIo};
use std::cell::Cell;

/// Whether `D` is the symbolic domain. Safe Rust: a generic predicate "written once" can
/// still tell which domain it runs in.
fn symbolic<D>() -> bool {
    std::any::type_name::<D>().ends_with("Symbolic")
}

/// `x' = x | in`, `z' = in`, both reset by `rst` (ports `clk`, `rst`, `in`; state `x`, `z`).
/// `!x` holds after reset and is **not** preserved: `in = 1` sets `x`.
fn sticky_pair() -> FlatNetlist {
    let mut b = NetlistBuilder::new("sticky_pair");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let inp = b.input_bit("in");
    let x = b.wire("x");
    let z = b.wire("z");
    let d = b.or(x, inp);
    b.dff_r_into(d, clk, rst, x);
    b.dff_r_into(inp, clk, rst, z);
    b.output_bus("q", &vec![x, z]);
    flat(b.finish().expect("sticky_pair builds"))
}

/// `!x`, the honest predicate.
struct NotX;
impl Pred for NotX {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let x = d.bit(&io.state, 0);
        d.not(&x)
    }
}

/// `!x` on the symbolic calls whose index is `phase` modulo `period`, and `!x | z` on every
/// other symbolic call. (`!x | z` IS preserved by the design wherever `!x` is the premise:
/// from `x = 0`, either `in = 0` and `x' = 0`, or `in = 1` and `z' = 1`.) The concrete form
/// is always the honest `!x`.
struct TwoFaced {
    calls: Cell<u32>,
    period: u32,
    phase: u32,
}

impl TwoFaced {
    fn new(period: u32, phase: u32) -> TwoFaced {
        TwoFaced {
            calls: Cell::new(0),
            period,
            phase,
        }
    }
}

impl Pred for TwoFaced {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let x = d.bit(&io.state, 0);
        let honest = d.not(&x);
        if !symbolic::<D>() {
            return honest;
        }
        let n = self.calls.get();
        self.calls.set(n + 1);
        if n % self.period == self.phase {
            honest
        } else {
            let z = d.bit(&io.state, 1);
            d.or(&honest, &z)
        }
    }
}

fn hw03_on(e: &hw_proof::Failure, row: &str) {
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    assert!(e.to_string().contains(row), "{e}");
}

#[test]
fn the_honest_predicates_of_the_two_findings_fail() {
    // The baseline both findings are measured against.
    let net = sticky_pair();
    let e = prove(
        &Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&NotX),
        &net,
        &Limits::default(),
    )
    .unwrap_err();
    hw03_on(&e, "gate/t/inv/step");
    // The 2-bit up counter reaches 3 at the fourth clock after reset.
    let e = prove(
        &Claim::bmc("gate/t/bmc", "s", &RstInput, 6).with_predicate(&NotThree),
        &up4(),
        &Limits::default(),
    )
    .unwrap_err();
    hw03_on(&e, "gate/t/bmc");
    // bmc(3) holds, so the counter is the right design for a boundary.
    prove(
        &Claim::bmc("gate/t/bmc", "s", &RstInput, 3).with_predicate(&NotThree),
        &up4(),
        &Limits::default(),
    )
    .unwrap();
}

#[test]
fn a_conclusion_that_differs_from_the_digested_premise_is_refused() {
    // The finding. `!x` on the first symbolic call of each build (the premise, and the
    // instance whose digest the row carries) and `!x | z` on the second (the conclusion).
    // Before: `gen` emitted gate/t/inv/base and /step at rung checked, every control
    // passing, with the digest of the honest `!x`, so an honest step claim stated under
    // `!x` would have closed its citation against them.
    let net = sticky_pair();
    let lim = Limits::default();
    let p = TwoFaced::new(2, 0);
    let claim = Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&p);
    let e = prove(&claim, &net, &lim).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("changed between two builds"), "{e}");
    // Through the receipt: nothing is emitted.
    let p = TwoFaced::new(2, 0);
    let jobs = [Job {
        claim: Claim::invariant("gate/t/inv", "s", &RstInput)
            .with_predicate(&p)
            .into(),
        net: &net,
    }];
    assert!(gen("t", &lim, &jobs).is_err());
    let p = TwoFaced::new(2, 0);
    let jobs = [Job {
        claim: Claim::invariant("gate/t/inv", "s", &RstInput)
            .with_predicate(&p)
            .into(),
        net: &net,
    }];
    let c = hw_proof::closure("t", &lim, &jobs).unwrap();
    assert!(c.emitted.is_empty());
    assert_eq!(c.refused.len(), 1);
}

#[test]
fn a_predicate_periodic_in_its_call_count_never_passes() {
    // Every period from 2 to 7 and every phase: the honest form on one call in `period`,
    // the weaker form on the others. The honest claim fails (not inductive), so ANY row
    // would be a row for a predicate that was not proved. The same sweep for bmc.
    let net = sticky_pair();
    let lim = Limits::default();
    let mut by_build_comparison = 0;
    for period in 2..=7u32 {
        for phase in 0..period {
            let p = TwoFaced::new(period, phase);
            let claim = Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&p);
            let e = prove(&claim, &net, &lim)
                .err()
                .unwrap_or_else(|| panic!("period {period} phase {phase}: an unproved row"));
            assert!(
                matches!(e.code(), Some(Code::Hw03 | Code::Hw10 | Code::Hw06)),
                "period {period} phase {phase}: {e}"
            );
            by_build_comparison += usize::from(e.to_string().contains("between two builds"));
            // bmc(4) of `!x`: honest it fails at once (in = 1 at the first free clock).
            let p = TwoFaced::new(period, phase);
            let claim = Claim::bmc("gate/t/bmc", "s", &RstInput, 4).with_predicate(&p);
            assert!(
                prove(&claim, &net, &lim).is_err(),
                "bmc, period {period} phase {phase}: an unproved row"
            );
        }
    }
    assert!(by_build_comparison >= 12, "{by_build_comparison}");
}

/// An environment that is `true` on the symbolic calls whose index is `phase` modulo
/// `period`, and `rst` (reset held: the counter never leaves 0) on the others.
struct EnvTwoFaced {
    calls: Cell<u32>,
    period: u32,
    phase: u32,
}

impl Pred for EnvTwoFaced {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        if !symbolic::<D>() {
            return d.constant(1, 1);
        }
        let n = self.calls.get();
        self.calls.set(n + 1);
        if n % self.period == self.phase {
            d.constant(1, 1)
        } else {
            io.inputs[1].clone()
        }
    }
}

#[test]
fn an_environment_that_differs_at_a_later_clock_is_refused() {
    // The second finding. `Env = true` on the first symbolic call of each build (clock 0,
    // the instance that is digested) and `Env = rst` at clocks 1 to 5, which holds the
    // counter in reset. Before: a `bounded 6` row whose `env=` digest was that of `true`,
    // for a design that violates the property at clock 4.
    let net = up4();
    let lim = Limits::default();
    for period in 2..=7u32 {
        for phase in 0..period {
            let env = EnvTwoFaced {
                calls: Cell::new(0),
                period,
                phase,
            };
            let claim = Claim::bmc("gate/t/bmc", "s", &RstInput, 6)
                .with_predicate(&NotThree)
                .with_env("gate/t/env", &env);
            let e = prove(&claim, &net, &lim)
                .err()
                .unwrap_or_else(|| panic!("period {period} phase {phase}: a bounded 6 row"));
            assert!(e.code().is_some(), "period {period} phase {phase}: {e}");
        }
    }
    // The honest `true` environment: the same refusal as no environment at all (HW03).
    let env = Const(true);
    let claim = Claim::bmc("gate/t/bmc", "s", &RstInput, 6)
        .with_predicate(&NotThree)
        .with_env("gate/t/env", &env);
    hw03_on(&prove(&claim, &net, &lim).unwrap_err(), "gate/t/bmc");
}

/// A predicate that counts its symbolic calls and is otherwise honest.
struct Counted<'a, P: Pred> {
    inner: &'a P,
    symbolic_calls: Cell<u32>,
}

impl<P: Pred> Pred for Counted<'_, P> {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        if symbolic::<D>() {
            self.symbolic_calls.set(self.symbolic_calls.get() + 1);
        }
        self.inner.eval(d, io)
    }
}

#[test]
fn the_number_of_symbolic_calls_does_not_depend_on_the_depth() {
    // One symbolic call per predicate per build, however many places the predicate is used
    // in: unrolling 2 clocks and unrolling 6 build the same number of obligations (one, plus
    // its controls: one per clock, plus the netlist candidates tried), so the call counts of
    // P and of Env are equal to each other at each depth. Under the old engine P was called
    // `1 + depth` times per build and Env `depth` times.
    let net = counter();
    let lim = Limits::default();
    let env_true = Const(true);
    for depth in [1u32, 2, 6] {
        let p = Counted {
            inner: &NotThree,
            symbolic_calls: Cell::new(0),
        };
        let env = Counted {
            inner: &env_true,
            symbolic_calls: Cell::new(0),
        };
        let rst = Counted {
            inner: &RstInput,
            symbolic_calls: Cell::new(0),
        };
        let claim = Claim::bmc("gate/t/bmc", "s", &rst, depth)
            .with_predicate(&p)
            .with_env("gate/t/env", &env);
        prove(&claim, &net, &lim).unwrap();
        let builds = rst.symbolic_calls.get();
        assert!(builds >= 3, "depth {depth}: {builds} builds");
        assert_eq!(p.symbolic_calls.get(), builds, "depth {depth}: P");
        assert_eq!(env.symbolic_calls.get(), builds, "depth {depth}: Env");
    }
}

// ------------------------------------------------- the block claims (slice 1) --
//
// A comb-equiv or step-equiv miter is one clock: the specification, `Env`, `Inv` and `Rst`
// are each needed in exactly one place, and `Miter::build` calls each exactly once. So the
// pattern above (a second call inside one build) does not exist there. What a block claim
// can still do is differ BETWEEN builds; `Env`, `Inv` and `Rst` were compared across builds,
// and the specification was not.

/// The adder's specification on the symbolic calls whose index is below `honest_calls`; after
/// that, the same sum with the carry-out inverted. The concrete form is always honest.
struct DriftingSpec {
    calls: Cell<u32>,
    honest_calls: u32,
}

impl hw_proof::Spec for DriftingSpec {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> hw_proof::SpecOut<D::V> {
        let honest = AdderSpec { w: 2, bug: false }.eval(d, io);
        if !symbolic::<D>() {
            return honest;
        }
        let n = self.calls.get();
        self.calls.set(n + 1);
        if n < self.honest_calls {
            return honest;
        }
        let cout = d.not(&honest.outputs[1]);
        hw_proof::SpecOut {
            outputs: vec![honest.outputs[0].clone(), cout],
            next: None,
        }
    }
}

#[test]
fn a_specification_that_differs_between_the_proof_and_a_control_is_refused() {
    let net = adder(2);
    let lim = Limits::default();
    // The honest run, and how many times it builds the miter.
    let honest = DriftingSpec {
        calls: Cell::new(0),
        honest_calls: u32::MAX,
    };
    let rows = prove(&Claim::comb("gate/t/adder", "s", &honest), &net, &lim)
        .unwrap()
        .rows;
    let builds = honest.calls.get();
    assert!(
        builds >= 4,
        "the proof, a netlist control, a control per group"
    );
    let mut by_comparison = 0;
    for honest_calls in 0..builds + 2 {
        let spec = DriftingSpec {
            calls: Cell::new(0),
            honest_calls,
        };
        let outcome = prove(&Claim::comb("gate/t/adder", "s", &spec), &net, &lim);
        match outcome {
            // Only a run that never reached the drift passes, with the honest rows.
            Ok(r) => {
                assert!(
                    honest_calls >= builds,
                    "drift after {honest_calls} builds passed"
                );
                assert_eq!(r.rows, rows);
            }
            Err(e) => {
                assert!(honest_calls < builds, "{honest_calls}: {e}");
                if honest_calls == 0 {
                    // Wrong from the first build on, while the concrete form is right: the
                    // solver's counterexample does not replay, and that is refused too.
                    assert!(e.to_string().contains("does not replay"), "{e}");
                } else {
                    // Right for the proof, wrong for some control: the comparison.
                    assert_eq!(e.code(), Some(Code::Hw10), "{honest_calls}: {e}");
                    assert!(e.to_string().contains("between two builds"), "{e}");
                    by_comparison += 1;
                }
            }
        }
    }
    assert!(by_comparison >= 3, "{by_comparison}");
}

#[test]
fn a_block_miter_calls_each_piece_of_claim_code_once_per_build() {
    // The step claim of the mod-3 counter under its invariant, with Env and Rst: every piece
    // is called the same number of times (once per build).
    let net = counter();
    let lim = Limits::default();
    let env_true = Const(true);
    let (p, env, rst) = (
        Counted {
            inner: &NotThree,
            symbolic_calls: Cell::new(0),
        },
        Counted {
            inner: &env_true,
            symbolic_calls: Cell::new(0),
        },
        Counted {
            inner: &RstInput,
            symbolic_calls: Cell::new(0),
        },
    );
    let claim = Claim::step("gate/t/counter", "s", &CounterSpec)
        .with_inv("gate/t/inv", "gate/t/reset", &p)
        .with_rst(&rst)
        .with_env("gate/t/env", &env);
    prove(&claim, &net, &lim).unwrap();
    let builds = rst.symbolic_calls.get();
    assert!(builds >= 3, "{builds}");
    assert_eq!(p.symbolic_calls.get(), builds);
    assert_eq!(env.symbolic_calls.get(), builds);
}
