//! # What can go wrong with the harness itself (as opposed to a divergence it finds)

use std::fmt;

use crate::report::Divergence;

/// A failure of the harness or a divergence between the models. A divergence of the *netlist*
/// from the reference is not an error: it is the `Some(Divergence)` of
/// [`crate::Reference::check`]. A divergence found while *building* the reference (model against
/// plain interpreter or closed form) is, because then there is nothing trustworthy to compare
/// the netlist with.
#[derive(Debug, PartialEq, Eq)]
pub enum LockstepError {
    /// The reference itself is inconsistent: two of model, interpreter and closed form disagree.
    Diverged(Box<Divergence>),
    /// The ISA model refused its inputs.
    Model(String),
    /// The simulator refused something (unknown port, bad lane, ...).
    Sim(String),
    /// The netlist's flops are not the 229 the harness knows.
    Layout(String),
    /// A batch or scenario is malformed (no scenarios, more than 64, bad position).
    Scenario(String),
    /// A mutation does not fit the netlist it was applied to.
    Mutation(String),
}

impl fmt::Display for LockstepError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LockstepError::Diverged(d) => write!(f, "the reference is inconsistent: {d}"),
            LockstepError::Model(m) => write!(f, "ISA model: {m}"),
            LockstepError::Sim(m) => write!(f, "simulator: {m}"),
            LockstepError::Layout(m) => write!(f, "netlist layout: {m}"),
            LockstepError::Scenario(m) => write!(f, "scenario: {m}"),
            LockstepError::Mutation(m) => write!(f, "mutation: {m}"),
        }
    }
}

impl std::error::Error for LockstepError {}

impl From<hardware_vm::hnl::HnlError> for LockstepError {
    fn from(e: hardware_vm::hnl::HnlError) -> Self {
        LockstepError::Sim(format!("{e:?}"))
    }
}
