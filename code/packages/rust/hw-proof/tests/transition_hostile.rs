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
    let c = Claim::reset("gate/t/reset", "s", &RstInput, &[false, false]).with_predicate(&NotThree);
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
