//! Counting the work the tokenizer does, for tests that must show it grows
//! linearly with the input.
//!
//! A stopwatch cannot show that reliably on a shared machine. Counts can: the
//! same input always produces the same numbers.
//!
//! ```text
//! input of size N   ->  count c
//! input of size 4N  ->  count about 4c   linear
//!                       count about 16c  quadratic
//! ```
//!
//! The meter is injected with [`Tokenizer::with_work_meter`]. Without one (the
//! default) each metering point is a single `Option` check.
//!
//! **What it cannot see.** Only work that passes a metering point is counted: a
//! loop or a clone added elsewhere, without a `record` call, is invisible here.

use std::panic::{RefUnwindSafe, UnwindSafe};

use super::{CurrentToken, Tokenizer};

/// The kinds of work that are counted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    /// Input bytes handed to the state machine (again for each reconsume), and
    /// bytes of the temporary buffer read when it is resolved or flushed.
    Scanned,
    /// Bytes by which a token, text or temporary buffer grew.
    Appended,
    /// Attribute names compared or looked up while removing duplicates.
    NameComparisons,
}

/// A sink for work counts.
///
/// The bounds keep [`Tokenizer`], which holds the meter, `Send`, `Sync`,
/// `UnwindSafe` and `RefUnwindSafe`.
pub trait WorkMeter: Send + Sync + UnwindSafe + RefUnwindSafe {
    /// Add `units` of `work`.
    fn record(&mut self, work: Work, units: usize);
}

/// Buffer lengths: text, temporary, current token, attribute name and value.
pub(crate) type Lengths = [usize; 5];

/// Position of the temporary buffer in [`Lengths`].
const TEMPORARY: usize = 1;

impl Tokenizer {
    /// Count this tokenizer's work into `meter`.
    pub fn with_work_meter(mut self, meter: Box<dyn WorkMeter>) -> Self {
        self.meter = Some(meter);
        self
    }

    pub(crate) fn meter(&mut self, work: Work, units: usize) {
        if let Some(meter) = self.meter.as_mut() {
            meter.record(work, units);
        }
    }

    /// The buffer lengths now, or `None` when nobody is counting.
    pub(crate) fn metered_lengths(&self) -> Option<Lengths> {
        self.meter.as_ref()?;
        let token = match &self.current_token {
            None => 0,
            Some(CurrentToken::StartTag { name, .. } | CurrentToken::EndTag { name }) => name.len(),
            Some(CurrentToken::Comment { data }) => data.len(),
            Some(CurrentToken::ProcessingInstruction { target, data }) => target.len() + data.len(),
            Some(CurrentToken::Doctype {
                name,
                public_identifier,
                system_identifier,
                ..
            }) => [name, public_identifier, system_identifier]
                .iter()
                .map(|part| part.as_ref().map_or(0, String::len))
                .sum(),
        };
        let attribute = self.current_attribute.as_ref();
        Some([
            self.text_buffer.len(),
            self.temporary_buffer.len(),
            token,
            attribute.map_or(0, |a| a.name.len()),
            attribute.map_or(0, |a| a.value.len()),
        ])
    }

    /// Count what one action did to the buffers since `before`.
    pub(crate) fn meter_buffers(&mut self, before: Option<Lengths>) {
        let (Some(before), Some(after)) = (before, self.metered_lengths()) else {
            return;
        };
        let grown = before
            .iter()
            .zip(after)
            .map(|(old, new)| new.saturating_sub(*old))
            .sum();
        self.meter(Work::Appended, grown);
        if after[TEMPORARY] < before[TEMPORARY] {
            self.meter(Work::Scanned, before[TEMPORARY]);
        }
    }
}
