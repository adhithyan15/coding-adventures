//! Refusal arms of the miter and obligation builders, reached **through the public API**.
//!
//! The unit tests of `src/miter.rs` and `src/induct.rs` reach the same arms with crate-private
//! access. These tests are here because a refusal that only a unit test can provoke says less
//! than one a caller can: each claim below is one a user of the crate could write.
//!
//! ```text
//!   arm                                                    how a caller reaches it
//!   -----------------------------------------------------  ---------------------------------
//!   two unnamed conjuncts (HW10)                           with_predicate twice
//!   the obligation is over its AND budget (HW01), at       a small `max_ands`, swept so that
//!     the unrolling, at a predicate instance, at the end   every place the budget is read
//!     of the build, and inside a predicate                 is the place that refuses once
//!   a block claim's Inv is over the budget (HW01)          the same sweep on a citing claim
//! ```

mod common;
use common::*;
use hw_proof::{BvDomain, Claim, Code, Limits, Pred, SpecIo};
use std::collections::BTreeSet;

#[test]
fn two_unnamed_predicates_are_refused() {
    // One unnamed predicate is `<id>/base` and `<id>/step`; a second would need the same ids.
    let claim = Claim::invariant("gate/t/inv", "s", &RstInput)
        .with_predicate(&NotThree)
        .with_predicate(&NotThreeMux);
    let e = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
    assert!(e.to_string().contains("all named"), "{e}");
    let claim = Claim::bmc("gate/t/bmc", "s", &RstInput, 2)
        .with_predicate(&NotThree)
        .with_predicate(&NotThreeMux);
    let e = prove(&claim, &counter(), &Limits::default()).unwrap_err();
    assert_eq!(e.code(), Some(Code::Hw10), "{e}");
}

/// A state predicate that costs AND nodes: the parity of the two state bits, compared with
/// itself rotated (`width` rounds of xor that the graph does not fold away entirely).
struct Costly(usize);

impl Pred for Costly {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let q0 = d.bit(&io.state, 0);
        let q1 = d.bit(&io.state, 1);
        let both = d.and(&q0, &q1);
        let mut acc = d.not(&both);
        // (acc & q0) | (acc & !q0) is acc again, in nodes the builder has to make.
        for k in 0..self.0 {
            let pick = if k % 2 == 0 { q0.clone() } else { q1.clone() };
            let npick = d.not(&pick);
            let hi = d.and(&acc, &pick);
            let lo = d.and(&acc, &npick);
            acc = d.or(&hi, &lo);
        }
        acc
    }
}

/// Every AND budget from 0 up to the first that passes: the messages of the refusals.
fn sweep(run: impl Fn(&Limits) -> Result<(), hw_proof::Failure>) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    for max_ands in 0..400 {
        let lim = Limits {
            max_ands,
            ..Limits::default()
        };
        match run(&lim) {
            Ok(()) => return seen,
            Err(e) => {
                // Too small a budget is never anything but HW01: not a counterexample, not a
                // pass, not an internal error.
                assert_eq!(e.code(), Some(Code::Hw01), "max_ands {max_ands}: {e}");
                // The number in the message varies; keep the words.
                let words: String = e
                    .to_string()
                    .chars()
                    .filter(|c| !c.is_ascii_digit())
                    .collect();
                seen.insert(words);
            }
        }
    }
    panic!("no budget below 400 passed: {seen:#?}")
}

#[test]
fn a_transition_obligation_is_refused_at_every_place_its_budget_is_read() {
    let net = counter();
    let p = Costly(6);
    // bmc(4): four copies of the cut, the predicate once and three more instances of it.
    let bmc = sweep(|lim| {
        let claim = Claim::bmc("gate/t/bmc", "s", &RstInput, 4).with_predicate(&p);
        prove(&claim, &net, lim).map(|_| ())
    });
    let inv = sweep(|lim| {
        let claim = Claim::invariant("gate/t/inv", "s", &RstInput).with_predicate(&p);
        prove(&claim, &net, lim).map(|_| ())
    });
    let all: Vec<&String> = bmc.iter().chain(&inv).collect();
    for needle in [
        // The predicate's own call ran out (the domain's fault record).
        "over its size budget",
        // A derived instance (P at a next state) would not fit: refused before it is added.
        "the instances of the predicates need more than the budget",
        // Everything was built and the total is over.
        "the obligation has",
    ] {
        assert!(
            all.iter().any(|m| m.contains(needle)),
            "no refusal says {needle:?}: {all:#?}"
        );
    }
}

#[test]
fn a_block_claim_whose_invariant_is_over_the_budget_is_hw01() {
    // The step claim of the counter under a costly (and true) form of `q != 3`: with a budget
    // that fits the netlist and the specification and not the invariant, the build is refused
    // for size, and never proves the claim without its invariant.
    let net = counter();
    let p = Costly(6);
    let seen = sweep(|lim| {
        let claim = Claim::step("gate/t/counter", "s", &CounterSpec)
            .with_inv("gate/t/inv", "gate/t/reset", &p)
            .with_rst(&RstInput);
        prove(&claim, &net, lim).map(|_| ())
    });
    assert!(!seen.is_empty());
    // Without the invariant the claim is false (state 3), so a budget that dropped the
    // invariant and went on would have produced a counterexample: the sweep saw none.
    let bare = Claim::step("gate/t/counter", "s", &CounterSpec);
    assert_eq!(
        prove(&bare, &net, &Limits::default()).unwrap_err().code(),
        Some(Code::Hw03)
    );
}
