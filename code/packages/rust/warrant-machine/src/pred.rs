//! # One `boundary` or `inv` conjunct, as hw-proof's `Pred`
//!
//! hw-proof hands a predicate the whole flat state; a Warrant model takes its leaves. So the
//! conjunct slices each leaf out by its offset and lowers the conjunct's model on them.

use crate::domain::lower_in;
use crate::prepare::Prepared;
use hw_proof::{BvDomain, Pred, SpecIo};
use std::sync::atomic::{AtomicBool, Ordering};
use warrant_bitblast::LowerLimits;

/// The conjunct whose body is `model`.
pub struct Conjunct<'p, 'a, 'f> {
    p: &'p Prepared<'a, 'f>,
    model: &'p str,
    lowering: LowerLimits,
    /// Set if `eval` could not lower the model: the whole discharge is then an error.
    failed: AtomicBool,
}

impl<'p, 'a, 'f> Conjunct<'p, 'a, 'f> {
    /// The conjunct `model` (a synthetic model of `p`), lowered under `lowering`.
    pub fn new(p: &'p Prepared<'a, 'f>, model: &'p str, lowering: LowerLimits) -> Self {
        Conjunct {
            p,
            model,
            lowering,
            failed: AtomicBool::new(false),
        }
    }

    /// Whether any evaluation of this conjunct could not be built. Its value was then a
    /// placeholder, and nothing computed from it may be reported.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// The synthetic model's name.
    pub fn model(&self) -> &str {
        self.model
    }
}

impl Pred for Conjunct<'_, '_, '_> {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let layout = &self.p.impl_m.state_layout;
        let mut args = Vec::with_capacity(layout.len());
        for l in layout {
            let lo = l.offset as usize;
            args.push(d.slice(&io.state, lo + l.width as usize - 1, lo));
        }
        // Every conjunct was lowered under these budgets before the driver ran
        // (`discharge::dry_run`), so this cannot fail. `Pred::eval` has no way to say so if
        // it ever did: record it, and `discharge` refuses the whole claim.
        let (file, checked) = (self.p.file, self.p.checked);
        let out = lower_in(d, file, checked, self.model, &args, self.lowering);
        let value = out.ok().and_then(|v| v.into_iter().next());
        value.unwrap_or_else(|| {
            self.failed.store(true, Ordering::Relaxed);
            d.constant(1, 0)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::DischargeLimits;
    use crate::load::with_document;
    use crate::prepare::with_prepared;

    #[test]
    fn a_conjunct_that_cannot_be_lowered_says_so() {
        let source = include_str!(
            "../../../../specs/fixtures/warrant-profile-machine-check-v1/pos-refines-two-clock.warrant"
        );
        let limits = DischargeLimits::default();
        with_document(source.as_bytes(), |file, checked| {
            with_prepared(file, checked, "acc_two_clock", &limits, |p| {
                let good = p.boundary[0].1;
                for (model, fails) in [(good, false), ("no_such_model", true)] {
                    let c = Conjunct::new(p, model, limits.blast.lowering());
                    let mut d = hw_proof::Concrete::new();
                    let state = d.constant(11, 0);
                    let inputs = d.constant(5, 0);
                    c.eval(
                        &mut d,
                        &SpecIo {
                            state,
                            inputs: vec![inputs],
                        },
                    );
                    assert_eq!((c.failed(), c.model()), (fails, model));
                }
                Ok(())
            })
        })
        .unwrap()
        .unwrap();
    }
}
