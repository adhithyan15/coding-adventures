//! Will the snapshot fit in the log's reserve?
//!
//! `record-log` promises that compaction succeeds only if the snapshot needs
//! no more segments than are reserved. The ledger keeps that true by refusing an
//! attempt whose **worst case** snapshot would not fit.
//!
//! Records do not span segments. The snapshot is written in a fixed order, so
//! the number of segments it needs can be computed exactly by filling them one
//! after another ("next fit"), with every record at its largest. Next fit in a
//! fixed order never needs *fewer* segments when records grow, so the real
//! snapshot, whose records are no larger and no more numerous, fits too.
//!
//! The budget must be **less than** the reserve. A salvage that erases nothing
//! writes its mark into one reserved segment (DQ00, "What salvage costs"), and
//! a full ledger still has to compact after it. So `reserve_segments` is at
//! least the worst snapshot's segments plus one. A second such salvage before
//! any compaction may take another, which this does not cover.

use record_log::Geometry;

use crate::record::{worst_history, HOLD, META, WORST_KEY};
use crate::types::LedgerConfig;

/// Header size and record overhead of the `record-log` format (DQ00).
const HEADER: u64 = 40;
const OVERHEAD: u64 = 24;

/// Fills segments one record after another.
#[derive(Clone, Copy)]
pub(crate) struct Packer {
    capacity: u64,
    unit: u64,
    used: u64,
    segments: u64,
}

impl Packer {
    pub(crate) fn new(geometry: Geometry) -> Self {
        let unit = u64::from(geometry.write_unit).max(1);
        let capacity =
            u64::from(geometry.segment_bytes).saturating_sub(HEADER.next_multiple_of(unit));
        let mut packer = Packer {
            capacity,
            unit,
            used: 0,
            segments: 1,
        };
        packer.add(META);
        packer
    }

    /// Adds `count` records of `len` payload bytes. A record that no segment
    /// can hold makes the total unreachably large.
    pub(crate) fn add_many(&mut self, len: usize, count: u64) {
        let size = (OVERHEAD + len as u64).next_multiple_of(self.unit);
        if size > self.capacity {
            if count > 0 {
                self.segments = u64::MAX;
            }
            return;
        }
        let here = ((self.capacity - self.used) / size).min(count);
        self.used += here * size;
        let rest = count - here;
        if rest > 0 {
            let per_segment = self.capacity / size;
            let more = rest.div_ceil(per_segment);
            self.segments = self.segments.saturating_add(more);
            self.used = (rest - (more - 1) * per_segment) * size;
        }
    }

    pub(crate) fn add(&mut self, len: usize) {
        self.add_many(len, 1);
    }

    /// The segments needed for what `compact_now` writes after the `Meta`
    /// record, **in that order** (next fit depends on it): every hold, the two
    /// key tables, `entries` entries of `entry` bytes, the history, and the end
    /// marker, all at their largest.
    pub(crate) fn finish(mut self, config: &LedgerConfig, entry: usize, entries: u64) -> u64 {
        self.add_many(HOLD, 3);
        self.add_many(WORST_KEY, 2 * u64::from(config.max_keys));
        self.add_many(entry, entries);
        self.add_many(
            worst_history(usize::from(config.max_meta)),
            u64::from(config.history),
        );
        self.add(0);
        self.segments
    }
}
