//! Where sequence numbers come from.
//!
//! The hub numbers events. Left alone it counts 1, 2, 3 from the moment it was
//! made, so the numbering starts again after a restart. A program that shows
//! the numbers to a remote reader can inject a source that does not (for
//! example one that starts at a saved boot epoch).
//!
//! The hub does not trust the source. An answer is used only if it is above the
//! previous number and no higher than [`MAX_SEQ_PROPOSAL`]; otherwise the hub
//! counts one up and records it ([`Hub::source_faults`]). A source that repeats
//! or goes backwards therefore cannot reorder anything, and one absurd answer
//! cannot use up the numbers. A source that jumps ahead (within the ceiling) leaves a hole
//! in the numbering that is **not** a loss; loss is only ever [`Lagged`].
//!
//! [`Lagged`]: crate::Delivery::Lagged
//! [`MAX_SEQ_PROPOSAL`]: crate::MAX_SEQ_PROPOSAL
//! [`Hub::source_faults`]: crate::Hub::source_faults

/// Proposes the number for the next event.
pub trait SeqSource {
    /// A number for the event after the one numbered `last` (0 before the
    /// first).
    fn next_seq(&mut self, last: u64) -> u64;
}

/// The default: one more than the last.
#[derive(Clone, Copy, Debug, Default)]
pub struct Counter;

impl SeqSource for Counter {
    fn next_seq(&mut self, last: u64) -> u64 {
        last.saturating_add(1)
    }
}
