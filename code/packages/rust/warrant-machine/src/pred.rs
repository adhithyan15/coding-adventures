//! # One `boundary` or `inv` conjunct, as hw-proof's `Pred`
//!
//! hw-proof hands a predicate the whole flat state; a Warrant model takes its leaves. So the
//! conjunct slices each leaf out by its offset and lowers the conjunct's model on them.

use crate::domain::lower_in;
use crate::prepare::Prepared;
use hw_proof::{BvDomain, Pred, SpecIo};
use warrant_bitblast::LowerLimits;

/// The conjunct whose body is `model`.
pub struct Conjunct<'p, 'a, 'f> {
    /// The claim.
    pub p: &'p Prepared<'a, 'f>,
    /// The synthetic model of the conjunct.
    pub model: &'p str,
    /// The lowering budgets.
    pub lowering: LowerLimits,
}

impl Pred for Conjunct<'_, '_, '_> {
    fn eval<D: BvDomain>(&self, d: &mut D, io: &SpecIo<D::V>) -> D::V {
        let layout = &self.p.impl_m.state_layout;
        let mut args = Vec::with_capacity(layout.len());
        for l in layout {
            let lo = l.offset as usize;
            args.push(d.slice(&io.state, lo + l.width as usize - 1, lo));
        }
        // `Pred::eval` cannot fail. Every conjunct was lowered under these budgets before the
        // driver ran (`discharge::dry_run`), so this cannot either; if it ever did, "false"
        // fails closed (a vacuous premise, or a refuted conclusion).
        let (file, checked) = (self.p.file, self.p.checked);
        let out = lower_in(d, file, checked, self.model, &args, self.lowering);
        let value = out.ok().and_then(|v| v.into_iter().next());
        value.unwrap_or_else(|| d.constant(1, 0))
    }
}
