//! # `GcError` — running out of memory *during* a collection
//!
//! A garbage collector needs memory of its own while it works: a list of objects
//! still to be scanned, a table of where each moved object went, a set of old
//! objects that point at young ones.  It needs that memory at exactly the moment
//! memory is scarce.
//!
//! Rust's default `Vec::push` aborts the whole process when the allocator says
//! no.  Nothing can catch that, so a program that runs out of memory inside a
//! collection just disappears.  Every growth a collection performs therefore
//! goes through `try_reserve` and reports a [`GcError`] instead.
//!
//! ## The invariant every caller can rely on
//!
//! > **A collection that returns `Err` has freed nothing, moved nothing and
//! > rewritten nothing.**  Every live object is where it was, and a later
//! > collection behaves exactly as if the failed one had never been asked for.
//!
//! The collector gets this by **reserving first and mutating second**: each
//! phase asks for the most it could possibly need before it touches the heap,
//! so there is one failure point, and it is in front of all the work.
//!
//! The enum is *closed* on purpose (no `#[non_exhaustive]`, no `String`
//! payloads): a consumer can match every case, and building the error itself
//! never allocates.

use std::fmt;

/// Which part of the collector was asking for memory when it was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcPhase {
    /// Gathering the list of roots, before the collection proper starts.
    RootGathering,
    /// A full stop-the-world mark and sweep.
    FullCollection,
    /// A young-generation-only collection.
    MinorCollection,
    /// Starting an incremental cycle.
    IncrementalStart,
    /// Finishing an incremental cycle (sweep and bookkeeping).
    IncrementalFinish,
    /// Deciding which objects a compacting collector may move.
    MobilityClassification,
    /// A compacting (moving) full collection.
    Compaction,
    /// A compacting (moving) young-generation collection.
    MinorCompaction,
}

impl GcPhase {
    /// The phase as it reads inside a sentence.
    fn words(self) -> &'static str {
        match self {
            GcPhase::RootGathering => "root gathering",
            GcPhase::FullCollection => "a full collection",
            GcPhase::MinorCollection => "a minor collection",
            GcPhase::IncrementalStart => "the start of an incremental collection",
            GcPhase::IncrementalFinish => "the end of an incremental collection",
            GcPhase::MobilityClassification => "mobility classification",
            GcPhase::Compaction => "a compacting collection",
            GcPhase::MinorCompaction => "a compacting minor collection",
        }
    }
}

/// The collector could not get the working memory it needed.
///
/// Each variant names the structure that could not grow; `phase` says what the
/// collector was doing, and `entries` / `bytes` say how much it asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GcError {
    /// The list of objects waiting to be scanned.
    Worklist {
        /// What the collector was doing.
        phase: GcPhase,
        /// Additional object pointers requested.
        entries: usize,
    },
    /// The set of old objects that may point at young ones.
    RememberedSet {
        /// What the collector was doing.
        phase: GcPhase,
        /// Additional set entries requested.
        entries: usize,
    },
    /// The list of root slots or root regions.
    Roots {
        /// What the collector was doing.
        phase: GcPhase,
        /// Additional roots requested.
        entries: usize,
    },
    /// The list of objects promoted to the old generation by this cycle.
    PromotionList {
        /// What the collector was doing.
        phase: GcPhase,
        /// Additional object pointers requested.
        entries: usize,
    },
    /// The table mapping each moved object's old address to its new one.
    ForwardingTable {
        /// What the collector was doing.
        phase: GcPhase,
        /// Additional table entries requested.
        entries: usize,
    },
    /// The set of movable objects returned by mobility classification.
    MovableSet {
        /// What the collector was doing.
        phase: GcPhase,
        /// Additional set entries requested.
        entries: usize,
    },
    /// The block of memory that moved objects are copied into.
    Arena {
        /// What the collector was doing.
        phase: GcPhase,
        /// Size of the block requested, in bytes.
        bytes: usize,
    },
    /// The heap's own list of those blocks.
    ArenaList {
        /// What the collector was doing.
        phase: GcPhase,
        /// Additional list entries requested.
        entries: usize,
    },
}

impl GcError {
    /// A stable small positive number for this kind of failure, for callers on
    /// the far side of a C ABI that cannot receive a Rust enum.
    pub const fn code(&self) -> i64 {
        match self {
            GcError::Worklist { .. } => 1,
            GcError::RememberedSet { .. } => 2,
            GcError::Roots { .. } => 3,
            GcError::PromotionList { .. } => 4,
            GcError::ForwardingTable { .. } => 5,
            GcError::MovableSet { .. } => 6,
            GcError::Arena { .. } => 7,
            GcError::ArenaList { .. } => 8,
        }
    }

    /// The phase that failed.
    pub const fn phase(&self) -> GcPhase {
        match *self {
            GcError::Worklist { phase, .. }
            | GcError::RememberedSet { phase, .. }
            | GcError::Roots { phase, .. }
            | GcError::PromotionList { phase, .. }
            | GcError::ForwardingTable { phase, .. }
            | GcError::MovableSet { phase, .. }
            | GcError::Arena { phase, .. }
            | GcError::ArenaList { phase, .. } => phase,
        }
    }

    /// How much was requested: bytes for [`GcError::Arena`], entries otherwise.
    pub const fn requested(&self) -> usize {
        match *self {
            GcError::Worklist { entries, .. }
            | GcError::RememberedSet { entries, .. }
            | GcError::Roots { entries, .. }
            | GcError::PromotionList { entries, .. }
            | GcError::ForwardingTable { entries, .. }
            | GcError::MovableSet { entries, .. }
            | GcError::ArenaList { entries, .. } => entries,
            GcError::Arena { bytes, .. } => bytes,
        }
    }
}

/// Two sentences: what happened, then the likely cause.
impl fmt::Display for GcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, unit) = match self {
            GcError::Worklist { .. } => ("its list of objects to scan", "entries"),
            GcError::RememberedSet { .. } => ("its set of old-to-young pointers", "entries"),
            GcError::Roots { .. } => ("its list of roots", "entries"),
            GcError::PromotionList { .. } => ("its list of promoted objects", "entries"),
            GcError::ForwardingTable { .. } => ("its table of moved objects", "entries"),
            GcError::MovableSet { .. } => ("its set of movable objects", "entries"),
            GcError::Arena { .. } => ("the block it copies moved objects into", "bytes"),
            GcError::ArenaList { .. } => ("its list of copy blocks", "entries"),
        };
        write!(
            f,
            "The garbage collector stopped during {} because it could not get {} more {} for {}. \
             The process is most likely out of memory, or close to a memory limit set on it.",
            self.phase().words(),
            self.requested(),
            unit,
            what,
        )
    }
}

impl std::error::Error for GcError {}

#[cfg(test)]
mod tests {
    use super::*;

    /// One of each variant, so the message contract is checked for all of them.
    fn all() -> [GcError; 8] {
        let phase = GcPhase::Compaction;
        let entries = 7;
        [
            GcError::Worklist { phase, entries },
            GcError::RememberedSet { phase, entries },
            GcError::Roots { phase, entries },
            GcError::PromotionList { phase, entries },
            GcError::ForwardingTable { phase, entries },
            GcError::MovableSet { phase, entries },
            GcError::Arena { phase, bytes: 7 },
            GcError::ArenaList { phase, entries },
        ]
    }

    #[test]
    fn every_variant_reports_phase_amount_two_sentences_and_a_distinct_code() {
        let mut codes: Vec<i64> = Vec::new();
        for e in all() {
            assert_eq!(e.phase(), GcPhase::Compaction);
            assert_eq!(e.requested(), 7);
            let text = e.to_string();
            assert!(text.contains("a compacting collection"), "{text}");
            assert!(text.contains(" 7 more "), "{text}");
            assert!(text.ends_with('.'), "{text}");
            assert_eq!(text.matches(". ").count(), 1, "two sentences: {text}");
            assert!(e.code() > 0);
            codes.push(e.code());
        }
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 8);
    }
}
