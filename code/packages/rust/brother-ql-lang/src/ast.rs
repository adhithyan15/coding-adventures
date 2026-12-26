//! A job as a typed tree, and the canonical writer.
//!
//! ```text
//!   Job { invalidate: 400,
//!         pages: [ Page { info, various, cut_every, expanded, margin, lines },
//!                  ... ] }
//! ```
//!
//! The tree holds only what a job is *free* to choose. Whatever the rules fix
//! (the line count, the page number, `0C` between pages and `1A` at the end,
//! the mode switch) is derived when writing, so a tree cannot disagree with
//! itself about it. That gives the two round-trip laws (PRN26):
//!
//! * `parse(write(job)) == job` for every job `write` accepts;
//! * `write(parse(bytes)) == bytes` for every job the validator accepts.
//!
//! The writer is for tests and tools. An encoder that used it would no longer
//! be checked by an independent reader.

use alloc::vec::Vec;

use command_stream::record::{uint_at, Value};
use command_stream::stream::Node;
use command_stream::validate::{RuleId, ValidationError};
use command_stream::{Error, ErrorKind};

use crate::flaw::{Flaw, Flaws};
use crate::model::ModelLimits;
use crate::table::*;
use crate::validator::{Engine, MODEL_RULE};

/// The free fields of the print-information command.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PrintInfo {
    /// Which fields are valid, plus the quality bit `40`.
    pub valid: u8,
    /// Media type: `0A` or `4A` for continuous tape.
    pub media: u8,
    pub width_mm: u8,
    pub length_mm: u8,
}

/// One page.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Page {
    pub info: PrintInfo,
    /// Various-mode flags; `40` is auto cut.
    pub various: u8,
    /// Cut every n pages; only with auto cut.
    pub cut_every: Option<u8>,
    /// Expanded-mode flags.
    pub expanded: u8,
    /// Feed margin in dots.
    pub margin: u16,
    /// Raster lines in the order sent, each one the model's line length.
    pub lines: Vec<Vec<u8>>,
}

/// A whole job.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Job {
    /// Length of the leading run of zeros.
    pub invalidate: u32,
    pub pages: Vec<Page>,
}

fn bad_input(rule: RuleId) -> ValidationError {
    ValidationError {
        rule,
        ..Error::new(0, ErrorKind::BadInput).into()
    }
}

/// Collects commands the rules have already accepted.
#[derive(Default)]
struct Builder {
    invalidate: u64,
    pages: Vec<Page>,
    open: Option<Page>,
}

impl Builder {
    fn keep(&mut self, node: &Node<'_>) {
        let value = |i| uint_at(&node.values, i).unwrap_or(0);
        let byte = |i| u8::try_from(value(i)).unwrap_or(0);
        match (node.id, self.open.as_mut()) {
            (INVALIDATE, _) => self.invalidate = node.len,
            (PRINT_INFO, _) => {
                self.open = Some(Page {
                    info: PrintInfo {
                        valid: byte(0),
                        media: byte(1),
                        width_mm: byte(2),
                        length_mm: byte(3),
                    },
                    various: 0,
                    cut_every: None,
                    expanded: 0,
                    margin: 0,
                    lines: Vec::new(),
                });
            }
            (VARIOUS_MODE, Some(page)) => page.various = byte(0),
            (CUT_EVERY, Some(page)) => page.cut_every = Some(byte(0)),
            (EXPANDED_MODE, Some(page)) => page.expanded = byte(0),
            (MARGIN, Some(page)) => page.margin = u16::try_from(value(0)).unwrap_or(0),
            (RASTER_LINE, Some(page)) => page.lines.push(node.payload.to_vec()),
            (PRINT | PRINT_FEED, _) => self.pages.extend(self.open.take()),
            _ => {}
        }
    }
}

impl Job {
    /// Reads a whole job under the validator's rules. Everything the validator
    /// would refuse (other than the page count and the loaded tape, which only
    /// the application knows) is refused here.
    pub fn parse(bytes: &[u8], model: &ModelLimits) -> Result<Job, ValidationError> {
        Self::parse_with(bytes, model, Flaws::default())
    }

    pub(crate) fn parse_with(
        bytes: &[u8],
        model: &ModelLimits,
        flaws: Flaws,
    ) -> Result<Job, ValidationError> {
        let mut engine = Engine::new(*model, None, None, flaws);
        let mut builder = Builder::default();
        engine.push(bytes, &mut |n| builder.keep(n))?;
        engine.finish(&mut |n| builder.keep(n))?;
        Ok(Job {
            invalidate: u32::try_from(builder.invalidate).map_err(|_| bad_input(RuleId::PARSE))?,
            pages: builder.pages,
        })
    }

    /// The canonical bytes. A job the rules refuse is not written: the result
    /// has been read back by [`Job::parse`] before it is returned.
    pub fn write(&self, model: &ModelLimits) -> Result<Vec<u8>, ValidationError> {
        self.write_with(model, Flaws::default())
    }

    pub(crate) fn write_with(
        &self,
        model: &ModelLimits,
        flaws: Flaws,
    ) -> Result<Vec<u8>, ValidationError> {
        let out = self.encode(model, flaws)?;
        // The defect switches apply to the bytes, not to this second reading,
        // so a mutant writer is observed as wrong bytes.
        Job::parse(&out, model)?;
        Ok(out)
    }

    fn encode(&self, model: &ModelLimits, flaws: Flaws) -> Result<Vec<u8>, ValidationError> {
        if !model.is_consistent() {
            return Err(bad_input(MODEL_RULE));
        }
        // Refuse an absurd size before allocating for it.
        let size = self
            .pages
            .iter()
            .try_fold(u64::from(self.invalidate), |sum, p| {
                p.lines.iter().try_fold(sum, |sum, l| {
                    sum.checked_add(command_stream::widen(l.len()))
                })
            });
        if size.is_none_or(|n| n > LIMITS.max_total_bytes) {
            return Err(bad_input(RuleId::PARSE));
        }

        let mut out = Vec::new();
        let mut put = |id, values: &[u64], payload: &[u8]| -> Result<(), ValidationError> {
            let values: Vec<Value<'_>> = values.iter().map(|&v| Value::Uint(v)).collect();
            TABLE.encode(id, &values, payload, &LIMITS, &mut out)?;
            Ok(())
        };
        put(INVALIDATE, &[u64::from(self.invalidate)], &[])?;
        put(INITIALIZE, &[], &[])?;
        for (i, page) in self.pages.iter().enumerate() {
            let info = page.info;
            let count = command_stream::widen(page.lines.len());
            put(SWITCH_MODE, &[1], &[])?;
            put(
                PRINT_INFO,
                &[
                    u64::from(info.valid),
                    u64::from(info.media),
                    u64::from(info.width_mm),
                    u64::from(info.length_mm),
                    count,
                    u64::from(i > 0),
                    0,
                ],
                &[],
            )?;
            let various = if flaws.has(Flaw::WriterDropsFlag) {
                page.various & !0x40
            } else {
                page.various
            };
            put(VARIOUS_MODE, &[u64::from(various)], &[])?;
            if let Some(n) = page.cut_every {
                put(CUT_EVERY, &[u64::from(n)], &[])?;
            }
            put(EXPANDED_MODE, &[u64::from(page.expanded)], &[])?;
            let margin = if flaws.has(Flaw::WriterSwapsBytes) {
                page.margin.swap_bytes()
            } else {
                page.margin
            };
            put(MARGIN, &[u64::from(margin)], &[])?;
            for line in &page.lines {
                put(RASTER_LINE, &[command_stream::widen(line.len())], line)?;
            }
            let last = i.checked_add(1) == Some(self.pages.len());
            put(if last { PRINT_FEED } else { PRINT }, &[], &[])?;
        }
        Ok(out)
    }
}
