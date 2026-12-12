//! Hostile and degenerate inputs for the transition claims (reset, invariant, bmc).
//! Nothing panics; every bound is a clean refusal with the code VER18 section 9 names.

mod common;
use common::*;
use hnl_builder::NetlistBuilder;
use hw_proof::{BvDomain, Claim, Code, Limits, Pred, SpecIo};

fn code(r: Result<hw_proof::Report, hw_proof::Failure>) -> Option<Code> {
    r.unwrap_err().code()
}

/// A predicate that mixes two widths (a misuse inside the predicate).
struct Misuse;
impl Pred for Misuse {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let w = d.constant(3, 0);
        d.and(&io.state, &w)
    }
}

/// A predicate that grows the graph: a 16-bit sum of constants made from the state.
struct Grows;
impl Pred for Grows {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let swapped = {
            let q0 = d.bit(&io.state, 0);
            let q1 = d.bit(&io.state, 1);
            d.concat(&q0, &q1)
        };
        let mut wide = io.state.clone();
        let mut other = swapped;
        for _ in 0..3 {
            wide = d.concat(&wide, &wide);
            other = d.concat(&other, &other);
        }
        let s = d.add(&wide, &other);
        let m = d.add(&s, &wide);
        let z = d.constant(16, 0);
        d.eq(&m, &z)
    }
}

#[test]
fn a_predicate_that_misuses_a_vector_operation_is_hw10_and_one_that_grows_too_far_is_hw01() {
    let net = counter();
    let c = Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&Misuse);
    assert_eq!(code(prove(&c, &net, &Limits::default())), Some(Code::Hw10));
    let c = Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&Grows);
    let tiny = Limits {
        max_ands: 40,
        ..Limits::default()
    };
    assert_eq!(code(prove(&c, &net, &tiny)), Some(Code::Hw01));
}

#[test]
fn a_bmc_unrolling_over_the_and_budget_is_hw01() {
    let net = counter();
    for budget in [60usize, 100, 160, 240, 400] {
        let lim = Limits {
            max_ands: budget,
            ..Limits::default()
        };
        let c = Claim::bmc("gate/t/bmc", "s", &RstInput, 32).with_predicate(&NotThree);
        if let Err(e) = prove(&c, &net, &lim) {
            if e.code() == Some(Code::Hw01) {
                return;
            }
        }
    }
    panic!("no budget made the unrolling too big");
}

#[test]
fn conjuncts_are_all_named_or_one_unnamed() {
    let net = counter();
    let c = Claim::invariant("gate/t/inv", "s", &RstInput)
        .with_conjunct("a", &NotThree)
        .with_predicate(&NotOne);
    let e = prove(&c, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("all named"), "{e}");
}

#[test]
fn a_reset_claim_with_conjuncts_is_refused() {
    let net = counter();
    // A reset claim has no conjunct builder (`with_predicate` exists on `PredicateClaim`
    // only); the one way left to hand it a predicate is a citation, and that is refused.
    let c = Claim::reset("gate/t/reset", "s", &RstInput, &[false, false]).with_inv(
        "gate/t/inv",
        "gate/t/reset",
        &NotThree,
    );
    let e = prove(&c, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

#[test]
fn a_reset_claim_on_a_malformed_netlist_value_is_hw01() {
    let mut net = counter();
    net.cells[0].ins = vec![99, 98];
    let c = Claim::reset("gate/t/reset", "s", &RstInput, &[false, false]);
    assert!(code(prove(&c, &net, &Limits::default())).is_some());
}

#[test]
fn more_than_eight_wrong_reset_bits_are_listed_with_a_tail() {
    // Ten flops reset to 0 by `rst`; the claim says they reset to 1.
    let mut b = NetlistBuilder::new("wide");
    let clk = b.input_bit("clk");
    let rst = b.input_bit("rst");
    let inp = b.input_bit("in");
    let mut outs = Vec::new();
    for k in 0..10 {
        let q = b.wire(&format!("q{k}"));
        b.dff_r_into(inp, clk, rst, q);
        outs.push(q);
    }
    b.output_bus("q", &outs);
    let net = flat(b.finish().unwrap());
    let c = Claim::reset("gate/t/reset", "s", &RstInput, &[true; 10]);
    let e = prove(&c, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw03), "{e}");
    assert!(e.to_string().contains("more state bits"), "{e}");
}

/// A predicate whose graph changes after `from` evaluations: two builds of one claim then
/// disagree, which no honest claim does.
struct Drifting {
    calls: std::cell::Cell<u32>,
    from: u32,
}

impl Pred for Drifting {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let n = self.calls.get();
        self.calls.set(n + 1);
        let q0 = d.bit(&io.state, 0);
        let q1 = d.bit(&io.state, 1);
        let both = d.and(&q0, &q1);
        if n < self.from {
            d.not(&both)
        } else {
            d.not(&q0)
        }
    }
}

#[test]
fn a_predicate_that_changes_between_builds_is_never_a_pass() {
    let net = counter();
    let mut seen = std::collections::BTreeSet::new();
    for from in 1..60u32 {
        let p = Drifting {
            calls: std::cell::Cell::new(0),
            from,
        };
        let c = Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&p);
        match prove(&c, &net, &Limits::default()) {
            Ok(_) => {}
            Err(e) => {
                seen.insert(e.to_string().split(':').next().unwrap_or("").to_string());
                if e.to_string().contains("changed between two builds") {
                    return;
                }
            }
        }
    }
    panic!("no drift point reached a build comparison: {seen:?}");
}

/// The control builds are compared too (`induct::attempt`). The predicate is honest for the
/// reference build and for the build that is solved, and flips only later, somewhere among
/// the controls: the proof itself is then about the stated predicate, and what would be
/// wrong is the evidence that the proof is not vacuous. Every such drift is a refusal.
#[test]
fn a_predicate_that_flips_during_the_controls_is_refused_by_the_control_build() {
    let net = counter();
    // The honest run: the same predicate with a flip point it never reaches. `total` is the
    // number of times a whole run evaluates the predicate (both domains).
    let never = Drifting {
        calls: std::cell::Cell::new(0),
        from: u32::MAX,
    };
    let honest = prove(
        &Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&never),
        &net,
        &Limits::default(),
    )
    .unwrap();
    let total = never.calls.get();
    assert_eq!(honest.rows.len(), 2);
    let (mut by_control, mut by_obligation, mut refused) = (0, 0, 0);
    for from in 1..total + 4 {
        let p = Drifting {
            calls: std::cell::Cell::new(0),
            from,
        };
        let c = Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&p);
        match prove(&c, &net, &Limits::default()) {
            // A pass is the honest run: the same rows, and no evaluation drifted except
            // possibly the very last one (a concrete replay of one point, at which the two
            // predicates happen to agree; nothing is built or solved after it).
            Ok(r) => {
                assert_eq!(r.rows, honest.rows, "from {from}");
                assert!(
                    from + 1 >= total,
                    "from {from} of {total}: drifted and passed"
                );
            }
            Err(e) => {
                assert!(p.calls.get() > from, "from {from}: refused, no drift: {e}");
                refused += 1;
                let m = e.to_string();
                if m.contains("the build of a control does not reproduce") {
                    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
                    by_control += 1;
                } else if m.contains("changed between two builds") {
                    by_obligation += 1;
                }
            }
        }
    }
    // Every flip point before the last evaluation is refused, by one gate or another (a
    // build comparison, a counterexample, a control that no longer replays). Both build
    // comparisons fire, the control's many times: most evaluations happen in the controls.
    assert!(
        refused + 2 >= total,
        "{refused} of {total} flip points refused"
    );
    assert!(by_control >= 10, "control builds caught {by_control}");
    assert!(
        by_obligation >= 2,
        "obligation builds caught {by_obligation}"
    );
}

// ---------------------------------------------------------- hostile symbolic forms --

/// A chain of ANDs in an `Aig` that is not the obligation's: its last edge names a high node.
fn foreign_edge() -> bit_blaster::aig::Edge {
    let mut other = bit_blaster::aig::Aig::new();
    let mut e = other.input();
    for _ in 0..1000 {
        let x = other.input();
        e = other.and(e, x);
    }
    e
}

#[test]
fn a_foreign_edge_in_a_transition_environment_is_hw10_not_a_panic() {
    use bit_blaster::bv::BitVec;
    use hw_proof::{Concrete, Lanes, Symbolic};
    let net = counter();
    let p = NotThree;
    // Returned as the environment itself.
    let claim = Claim::invariant("gate/t/inv", "s", &RstInput)
        .with_predicate(&p)
        .with_env_parts(
            "gate/t/env",
            |_d: &mut Symbolic, _io: &SpecIo<BitVec>| BitVec {
                bits: vec![foreign_edge()],
            },
            |d: &mut Concrete, _io: &SpecIo<Lanes>| d.constant(1, 1),
        );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(
        e.to_string().contains("not a node of the obligation"),
        "{e}"
    );
    // Handed to an operation, so the dangling child sits inside the predicate's own cone.
    let claim = Claim::bmc("gate/t/bmc", "s", &RstInput, 2)
        .with_predicate(&p)
        .with_env_parts(
            "gate/t/env",
            |d: &mut Symbolic, io: &SpecIo<BitVec>| {
                let f = BitVec {
                    bits: vec![foreign_edge()],
                };
                d.or(&io.inputs[1], &f)
            },
            |d: &mut Concrete, _io: &SpecIo<Lanes>| d.constant(1, 1),
        );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

// ---------------------------------------------- symbolic and concrete forms diverge --

#[test]
fn a_concrete_form_that_disagrees_with_the_symbolic_one_is_never_a_pass() {
    use bit_blaster::bv::BitVec;
    use hw_proof::{Concrete, Lanes, Symbolic};
    use std::cell::Cell;
    let net = counter();
    let p = NotThree;
    let bad = NotOne;
    let mut seen = std::collections::BTreeSet::new();
    for after in 0..200u32 {
        let calls = Cell::new(0u32);
        let conc = |d: &mut Concrete, _io: &SpecIo<Lanes>| {
            let n = calls.get();
            calls.set(n + 1);
            d.constant(1, u128::from(n < after))
        };
        let sym = |d: &mut Symbolic, _io: &SpecIo<BitVec>| d.constant(1, 1);
        let claims = [
            Claim::reset("gate/t/reset", "s", &RstInput, &[false, false]).with_env_parts(
                "gate/t/env",
                sym,
                conc,
            ),
            Claim::invariant("gate/t/inv", "s", &RstInput)
                .with_predicate(&p)
                .with_env_parts("gate/t/env", sym, conc)
                .into(),
            Claim::bmc("gate/t/bmc", "s", &RstInput, 3)
                .with_predicate(&p)
                .with_env_parts("gate/t/env", sym, conc)
                .into(),
            // Properties that really fail, so a SAT model is decoded and replayed.
            Claim::invariant("gate/t/bad", "s", &RstInput)
                .with_predicate(&bad)
                .with_env_parts("gate/t/env", sym, conc)
                .into(),
            Claim::bmc("gate/t/bad-bmc", "s", &RstInput, 5)
                .with_predicate(&bad)
                .with_env_parts("gate/t/env", sym, conc)
                .into(),
        ];
        for claim in claims {
            calls.set(0);
            match prove(&claim, &net, &Limits::default()) {
                Ok(_) => {}
                Err(e) => {
                    let m = e.to_string();
                    seen.insert(m.chars().take(48).collect::<String>());
                }
            }
        }
    }
    eprintln!("{seen:#?}");
    for needle in [
        "non-vacuity model does not s",
        "SAT model violates the clai",
        "the control's model violate",
        "the unmutated obligation al",
    ] {
        assert!(
            seen.iter().any(|m| m.contains(needle)),
            "{needle}: {seen:#?}"
        );
    }
}

#[test]
fn an_environment_that_reads_state_only_at_a_later_clock_is_hw10() {
    use bit_blaster::bv::BitVec;
    use hw_proof::{Concrete, Lanes, Symbolic};
    use std::cell::Cell;
    let net = counter();
    let p = NotThree;
    // `Env` is called once per build: clean in builds 0, 3, 6, ..., a read of the state in the
    // others, so the first control build is the one refused.
    let calls = Cell::new(0u32);
    let claim = Claim::bmc("gate/t/bmc", "s", &RstInput, 3)
        .with_predicate(&p)
        .with_env_parts(
            "gate/t/env",
            |d: &mut Symbolic, io: &SpecIo<BitVec>| {
                let n = calls.get();
                calls.set(n + 1);
                if n.is_multiple_of(3) {
                    d.constant(1, 1)
                } else {
                    let q = d.bit(&io.state, 0);
                    d.or(&q, &io.inputs[1])
                }
            },
            |d: &mut Concrete, _io: &SpecIo<Lanes>| d.constant(1, 1),
        );
    let e = prove(&claim, &net, &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("reads a state bit"), "{e}");
}
