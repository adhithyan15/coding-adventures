//! A validator that can be told to misbehave (feature `testing` only).
//!
//! Whoever consumes a [`JobValidator`] has to do the right thing when it says
//! no early, says no half way through a job, or says yes to everything. This
//! wrapper makes each of those happen on demand:
//!
//! ```text
//!                     +-------------------- FaultingValidator ----+
//!   driver --push-->  | faults(Push)?  -- yes --> the fault       |
//!                     |       |                                   |
//!                     |       no --------------> inner validator  |
//!                     +-------------------------------------------+
//! ```
//!
//! **Where the faults come from** is the caller's choice: any
//! `FnMut(ValidatorOp) -> Option<ValidatorEffect>`. A closure over a list will
//! do, and so will a seeded fault script
//! (`move |op| plan.next(op)`), so this crate needs no dependency on one.
//!
//! **Failure latches.** As the [`JobValidator`] contract asks, after any
//! failure, injected or from the inner validator, every call returns that same
//! error until `reset`. A failed wrapper consults the fault source no further.
//!
//! This is not a validator to ship: [`ValidatorEffect::AcceptEverything`]
//! accepts any bytes at all, which is why the module is behind a feature.
//!
//! ```
//! use command_stream::testing::{FaultingValidator, ValidatorEffect, ValidatorOp};
//! use command_stream::validate::{JobSummary, JobValidator, RuleId, ValidationError};
//!
//! struct Yes;
//! impl JobValidator for Yes {
//!     fn push(&mut self, _: &[u8]) -> Result<(), ValidationError> { Ok(()) }
//!     fn finish(&mut self) -> Result<JobSummary, ValidationError> { Ok(JobSummary::default()) }
//!     fn reset(&mut self) {}
//! }
//!
//! let mut script = vec![ValidatorEffect::Reject(RuleId("T-1"))];
//! let mut validator = FaultingValidator::new(Yes, move |op| match op {
//!     ValidatorOp::Push => script.pop(),
//!     _ => None,
//! });
//! assert_eq!(validator.push(b"a").unwrap_err().rule, RuleId("T-1"));
//! validator.reset();
//! assert!(validator.push(b"a").is_ok() && validator.finish().is_ok());
//! ```

use crate::validate::{JobSummary, JobValidator, RuleId, ValidationError};
use crate::widen;

/// The calls a fault can be attached to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValidatorOp {
    /// Making the validator for a job ([`FaultingValidator::for_job`]).
    ForJob,
    Push,
    Finish,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ValidatorEffect {
    /// This call fails with this rule.
    Reject(RuleId),
    /// Let the first `bytes` bytes of the job through; the push that would go
    /// past them fails as a whole, and the inner validator never sees it.
    RejectAfter { bytes: u64 },
    /// From here to the next `reset`, say yes to everything without asking
    /// the inner validator. The summary then reports only the byte count.
    AcceptEverything,
}

/// The rule an injected [`ValidatorEffect::RejectAfter`] reports.
pub const FAULT: RuleId = RuleId("FAULT");

pub struct FaultingValidator<V, F> {
    inner: V,
    faults: F,
    /// Bytes offered and not refused since the last reset.
    bytes: u64,
    limit: Option<u64>,
    accepting: bool,
    failed: Option<ValidationError>,
}

fn injected(at: u64, rule: RuleId) -> ValidationError {
    ValidationError {
        at,
        command_index: 0,
        rule,
        cause: None,
    }
}

impl<V, F> FaultingValidator<V, F>
where
    V: JobValidator,
    F: FnMut(ValidatorOp) -> Option<ValidatorEffect>,
{
    /// Wraps a validator that already exists.
    pub fn new(inner: V, faults: F) -> Self {
        FaultingValidator {
            inner,
            faults,
            bytes: 0,
            limit: None,
            accepting: false,
            failed: None,
        }
    }

    /// Wraps a validator being made for a job, consulting `ForJob`: a
    /// `Reject` there means no validator; the other effects apply to the job.
    pub fn for_job(inner: V, faults: F) -> Result<Self, ValidationError> {
        let mut made = Self::new(inner, faults);
        made.consult(ValidatorOp::ForJob)?;
        Ok(made)
    }

    fn consult(&mut self, op: ValidatorOp) -> Result<(), ValidationError> {
        match (self.faults)(op) {
            None => {}
            Some(ValidatorEffect::Reject(rule)) => return Err(injected(self.bytes, rule)),
            Some(ValidatorEffect::RejectAfter { bytes }) => self.limit = Some(bytes),
            Some(ValidatorEffect::AcceptEverything) => {
                self.accepting = true;
                self.limit = None;
            }
        }
        Ok(())
    }

    /// Fails if `total` bytes would be past an armed limit.
    fn within(&self, total: u64) -> Result<(), ValidationError> {
        match self.limit {
            Some(limit) if total > limit => Err(injected(limit, FAULT)),
            _ => Ok(()),
        }
    }

    fn offered(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        self.consult(ValidatorOp::Push)?;
        let total = self.bytes.saturating_add(widen(bytes.len()));
        self.within(total)?;
        if !self.accepting {
            self.inner.push(bytes)?;
        }
        self.bytes = total;
        Ok(())
    }

    fn ended(&mut self) -> Result<JobSummary, ValidationError> {
        self.consult(ValidatorOp::Finish)?;
        self.within(self.bytes)?;
        if self.accepting {
            return Ok(JobSummary {
                bytes: self.bytes,
                ..JobSummary::default()
            });
        }
        self.inner.finish()
    }

    fn latch<T>(&mut self, result: Result<T, ValidationError>) -> Result<T, ValidationError> {
        if let Err(e) = &result {
            self.failed = Some(*e);
        }
        result
    }
}

impl<V, F> JobValidator for FaultingValidator<V, F>
where
    V: JobValidator,
    F: FnMut(ValidatorOp) -> Option<ValidatorEffect>,
{
    fn push(&mut self, bytes: &[u8]) -> Result<(), ValidationError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        let result = self.offered(bytes);
        self.latch(result)
    }

    fn finish(&mut self) -> Result<JobSummary, ValidationError> {
        if let Some(e) = self.failed {
            return Err(e);
        }
        let result = self.ended();
        self.latch(result)
    }

    /// Clears the failure and any effect in force. The fault source keeps its
    /// place: a one-shot fault does not come back.
    fn reset(&mut self) {
        self.bytes = 0;
        self.limit = None;
        self.accepting = false;
        self.failed = None;
        self.inner.reset();
    }
}
