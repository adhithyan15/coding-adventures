//! Balanced intervals and streaming intersections in logical coordinates.

use core::{iter::FusedIterator, num::NonZeroU32, ops::Range};

/// Partition a logical extent into ordered, balanced shard intervals.
///
/// Rank `i` owns `floor(i * length / count)..floor((i + 1) * length / count)`.
/// A rank can own an empty interval when the extent is smaller than the count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BalancedShards {
    length: u64,
    count: NonZeroU32,
}

/// A nonempty part of one source shard and one destination shard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShardIntersection {
    /// Rank within the source layout.
    pub source_rank: u32,
    /// Rank within the destination layout.
    pub destination_rank: u32,
    /// Half-open range in the common logical coordinate space.
    pub global: Range<u64>,
    /// Offset of the first coordinate relative to the source shard.
    pub source_offset: u64,
    /// Offset of the first coordinate relative to the destination shard.
    pub destination_offset: u64,
}

impl BalancedShards {
    /// Describe `count` shards over `0..length` using fixed-size metadata.
    pub const fn new(length: u64, count: NonZeroU32) -> Self {
        Self { length, count }
    }

    /// Look up a rank. Empty intervals are returned for valid empty ranks.
    pub fn interval(self, rank: u32) -> Option<Range<u64>> {
        (rank < self.count.get()).then(|| self.rank_interval(rank))
    }

    /// Stream nonempty intersections in increasing global coordinate order.
    ///
    /// Returns `None` for unequal lengths. Equal empty extents produce an
    /// empty iterator. The iterator allocates no memory and uses a fixed
    /// amount of work per span, independent of intervening empty ranks.
    pub fn intersections(
        self,
        destination: Self,
    ) -> Option<impl FusedIterator<Item = ShardIntersection>> {
        if self.length != destination.length {
            return None;
        }
        Some(Intersections {
            source: self,
            destination,
            cursor: 0,
        })
    }

    fn rank_interval(self, rank: u32) -> Range<u64> {
        // A valid rank is below count, so rank + 1 fits in u32. Both
        // boundaries lie within the u64 extent after exact widened division.
        let boundary = |index| {
            (u128::from(self.length) * u128::from(index) / u128::from(self.count.get())) as u64
        };
        boundary(rank)..boundary(rank + 1)
    }

    fn owner(self, coordinate: u64) -> (u32, Range<u64>) {
        // The first end boundary above x has index j = ceil((x + 1)N / L).
        // Its shard rank is j - 1. Writing ceil as floor after subtracting
        // one finds that rank directly, including after many empty shards.
        // The caller only supplies x < L, so L is positive and rank < N.
        let scaled = (u128::from(coordinate) + 1) * u128::from(self.count.get());
        let rank = ((scaled - 1) / u128::from(self.length)) as u32;
        (rank, self.rank_interval(rank))
    }
}

struct Intersections {
    source: BalancedShards,
    destination: BalancedShards,
    cursor: u64,
}

impl Iterator for Intersections {
    type Item = ShardIntersection;

    fn next(&mut self) -> Option<Self::Item> {
        let start = self.cursor;
        if start == self.source.length {
            return None;
        }

        let (source_rank, source) = self.source.owner(start);
        let (destination_rank, destination) = self.destination.owner(start);
        // Both owners contain start. The shorter remaining interval ends
        // this span and strictly advances the cursor toward the same extent.
        let end = source.end.min(destination.end);
        self.cursor = end;
        Some(ShardIntersection {
            source_rank,
            destination_rank,
            global: start..end,
            source_offset: start - source.start,
            destination_offset: start - destination.start,
        })
    }
}

impl FusedIterator for Intersections {}
