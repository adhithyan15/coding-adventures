//! A row producer that fails on demand.

use alloc::vec::Vec;

use fault_plan::FaultPlan;

use crate::{RasterError, RasterSpec, RowSource};

/// The one operation that can fail.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowOp {
    Row,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RowEffect {
    /// The producer reports an error instead of a row.
    Fail,
    /// The producer says it is done, too soon; it stays done.
    EndEarly,
    /// A row with a padding bit set (only visible on widths not divisible by 8).
    Dirty,
}

/// Yields the given rows, injecting faults from a plan.
pub struct ScriptedRows {
    spec: RasterSpec,
    rows: Vec<Vec<u8>>,
    next: usize,
    ended: bool,
    faults: FaultPlan<RowOp, RowEffect>,
}

impl ScriptedRows {
    /// `spec` is what the source claims; `rows` is what it really has, so a
    /// test can make the two disagree.
    pub fn new(spec: RasterSpec, rows: Vec<Vec<u8>>, faults: FaultPlan<RowOp, RowEffect>) -> Self {
        ScriptedRows {
            spec,
            rows,
            next: 0,
            ended: false,
            faults,
        }
    }
}

impl RowSource for ScriptedRows {
    fn spec(&self) -> RasterSpec {
        self.spec
    }

    fn next_row(&mut self, out: &mut [u8]) -> Result<bool, RasterError> {
        if self.ended {
            return Ok(false);
        }
        let effect = self.faults.next(RowOp::Row);
        match effect {
            Some(RowEffect::Fail) => return Err(RasterError::Producer("scripted failure")),
            Some(RowEffect::EndEarly) => {
                self.ended = true;
                return Ok(false);
            }
            _ => {}
        }
        let Some(row) = self.rows.get(self.next) else {
            return Ok(false);
        };
        if row.len() != out.len() {
            return Err(RasterError::RowBuffer {
                expected: row.len(),
                actual: out.len(),
            });
        }
        out.copy_from_slice(row);
        if effect == Some(RowEffect::Dirty) {
            if let Some(last) = out.last_mut() {
                *last |= 1;
            }
        }
        self.next += 1;
        Ok(true)
    }
}
