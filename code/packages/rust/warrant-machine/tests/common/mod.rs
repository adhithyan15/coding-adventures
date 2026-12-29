//! Documents and helpers the test files share.

#![allow(dead_code)]

use hw_proof::{ClockRun, Failure, Replay};
use warrant_machine::discharge::{
    discharge_document, discharge_document_with, ClaimReport, WitnessHook,
};
use warrant_machine::load::with_document;
use warrant_machine::prepare::with_prepared;
use warrant_machine::witness::Judge;
use warrant_machine::{Diagnostic, DischargeLimits};

/// The two-clock adder of VER04y 6.4, as the checker's own fixture has it.
pub const TWO_CLOCK: &str = include_str!(
    "../../../../../specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant"
);

/// `source` with `from` (which must occur) replaced by `to`.
pub fn edit(source: &str, from: &str, to: &str) -> String {
    assert!(source.contains(from), "the document has no {from:?}");
    source.replace(from, to)
}

/// Discharge claim `name` of `source` under `limits`.
pub fn run_with(
    source: &str,
    name: &str,
    limits: &DischargeLimits,
) -> Result<ClaimReport, Diagnostic> {
    discharge_document(source.as_bytes(), name, limits)
}

/// Discharge the two-clock claim of `source` under the default budgets.
pub fn run(source: &str) -> Result<ClaimReport, Diagnostic> {
    run_with(source, "acc_two_clock", &DischargeLimits::default())
}

/// The refusal of `source`, with `code` and every needle in its detail. Every refusal is also
/// checked for the forbidden words of VER04y 7.5.
pub fn refused(source: &str, code: &str, needles: &[&str]) -> Diagnostic {
    let d = run(source).expect_err("the claim must be refused");
    expect(&d, code, needles);
    d
}

/// `d` has `code`, mentions every needle and no forbidden word.
pub fn expect(d: &Diagnostic, code: &str, needles: &[&str]) {
    assert_eq!(d.code, code, "{d}");
    for n in needles {
        assert!(d.detail.contains(n), "{d} lacks {n:?}");
    }
    assert_eq!(
        hw_proof::labels::forbidden_word_in(&d.to_string()),
        None,
        "{d}"
    );
}

/// A one-clock machine (a counter modulo 3) refining itself, with no `out`, and an invariant
/// on each side.
pub const COUNTER: &str = r#"warrant counter v1 profile machine
  record C(n: Bits<2>)
  record E(en: Bool)

  model step(s: C, e: E) -> C = (
    if e.en then (if s.n == bits<2>(2) then C(bits<2>(0)) else C(s.n + bits<2>(1))) else s)
  model init(s: C) -> Bool = s.n == bits<2>(0)
  model in_range(s: C) -> Bool = s.n != bits<2>(3)

  machine Spec:
    state C
    inputs E
    init init
    step step
    inv in_range

  machine Impl:
    state C
    inputs E
    init init
    step step
    inv in_range

  model wire(s: C) -> C = C(s.n)

  refines same:
    impl Impl
    spec Spec
    abs wire
    steps 1
"#;

// ------------------------------------------------------- a second, lying evaluator --

/// A second engine that answers for another document: the evaluator of `source`. Offered as
/// the witness of a claim it disagrees with, it is what a wrong lowering looks like.
struct Other {
    source: String,
}

impl Other {
    fn ask<R>(
        &self,
        f: impl FnOnce(&Judge<'_, '_, '_>) -> Result<R, Failure>,
    ) -> Result<R, Failure> {
        let limits = DischargeLimits::default();
        with_document(self.source.as_bytes(), |file, checked| {
            let mut answer = None;
            let prepared = with_prepared(file, checked, "acc_two_clock", &limits, |p| {
                answer = Some(f(&Judge::new(p)));
                Ok(())
            });
            prepared.ok().and(answer)
        })
        .ok()
        .flatten()
        .unwrap_or_else(|| Err(Failure::Internal("no witness".to_string())))
    }
}

impl Replay for Other {
    fn run(&self, s: &[bool], is: &[Vec<bool>]) -> Result<ClockRun, Failure> {
        self.ask(|j| j.run(s, is))
    }
    fn init(&self, s: &[bool]) -> Result<bool, Failure> {
        self.ask(|j| j.init(s))
    }
    fn name(&self) -> &str {
        "another document's evaluator"
    }
}

pub fn with_witness(claim_source: &str, witness_source: &str) -> Diagnostic {
    let witness = witness_source.to_string();
    let hook: Box<WitnessHook> = Box::new(move |_| {
        Box::new(Other {
            source: witness.clone(),
        })
    });
    discharge_document_with(
        claim_source.as_bytes(),
        "acc_two_clock",
        &DischargeLimits::default(),
        Some(&*hook),
    )
    .unwrap_err()
}
