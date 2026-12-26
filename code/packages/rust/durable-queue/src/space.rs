//! Will the snapshot fit in the log's reserve?
//!
//! `record-log` promises that compaction succeeds only if the snapshot needs
//! no more segments than are reserved. The queue keeps that true by refusing a
//! publish whose **worst case** snapshot would not fit.
//!
//! Records do not span segments. The snapshot is written in a fixed order, so
//! the number of segments it needs can be computed exactly by filling them one
//! after another ("next fit"), with every record at its largest. Next fit in a
//! fixed order never needs *fewer* segments when records grow, so the real
//! snapshot, whose records are no larger and no more numerous, fits too.

use record_log::Geometry;

use crate::record::{worst_history, MAX_OWNER, META, WORST_KEY, WORST_LATEST, WORST_SUBSCRIBER};
use crate::types::QueueConfig;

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
        packer.add(META + 1 + MAX_OWNER);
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

    /// The segments needed once the history, subscriptions, compact keys, the
    /// key table and the end marker, all at their largest, follow what has been
    /// added.
    pub(crate) fn finish(mut self, config: &QueueConfig) -> u64 {
        let subs = usize::from(config.max_subscriptions);
        self.add_many(
            worst_history(usize::from(config.max_meta), subs),
            u64::from(config.history),
        );
        self.add_many(
            WORST_SUBSCRIBER,
            u64::from(config.max_topics) * u64::from(config.max_subscriptions),
        );
        self.add_many(WORST_LATEST, u64::from(config.max_compact_keys));
        self.add_many(WORST_KEY, u64::from(config.retention.max_entries));
        self.add(0);
        self.segments
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A record that would fit after a 32-byte header does not fit after the
    /// real 40-byte one, so the packer must not promise it.
    #[test]
    fn the_segment_header_is_counted_at_its_full_length() {
        let geometry = Geometry {
            segments: 4,
            segment_bytes: 1024,
            erased: 0xFF,
            write_unit: 1,
        };
        for (len, fits) in [(1024 - 40 - 24, true), (1024 - 40 - 24 + 1, false)] {
            let mut packer = Packer::new(geometry);
            packer.add(len);
            assert_eq!(packer.segments != u64::MAX, fits, "{len}");
        }
    }

    /// The first record of a snapshot may carry the longest owner tag.
    #[test]
    fn the_first_record_is_counted_with_the_longest_owner_tag() {
        let geometry = Geometry {
            segments: 4,
            segment_bytes: 240,
            erased: 0xFF,
            write_unit: 1,
        };
        // 200 bytes, less the first record (24 + 19 + 33) and an overhead.
        for (len, segments) in [(100, 1), (101, 2)] {
            let mut packer = Packer::new(geometry);
            packer.add(len);
            assert_eq!(packer.segments, segments, "{len}");
        }
    }

    /// Nothing of an oversized record is nothing.
    #[test]
    fn none_of_an_unfittable_record_takes_no_room() {
        let geometry = Geometry {
            segments: 4,
            segment_bytes: 256,
            erased: 0xFF,
            write_unit: 1,
        };
        let mut packer = Packer::new(geometry);
        packer.add_many(1_000, 0);
        assert_eq!(packer.segments, 1);
    }
}
