# NN38d — Balanced shard layout

A repartition plan describes how two shard layouts cover the same
one-dimensional logical tensor or checkpoint extent. Its units are logical
coordinates. The caller decides how each coordinate is represented and moved.

## Shard intervals

The length `L` is an unsigned 64-bit integer. The shard count `N` is a
nonzero unsigned 32-bit integer. A valid rank `i` lies in `0..N`.
Its half-open interval is

```text
[floor(i * L / N), floor((i + 1) * L / N))
```

The boundary at rank zero is zero and the final boundary is `L`.
Intervals meet in rank order. Their widths differ by at most one.
Empty intervals retain their ranks, including when all intervals are empty.
A rank outside the shard count has no interval.

## Intersection stream

Two layouts with equal lengths can be intersected. The stream visits each
nonempty intersection in increasing coordinate order. Each span contains
its half-open global range, the source and destination ranks, and offsets
from the start of each corresponding rank interval to the span's start.
Adjacent spans meet at a source or destination boundary. Together they cover
`0..L` exactly once. A zero length yields an empty stream. Different lengths
are refused before a stream is created.

The stream holds the next coordinate `x`. For `x < L`, its owner in a layout
has rank `floor(((x + 1) * N - 1) / L)`. The next span ends at the smaller
end boundary of its two owners. This computes the owners directly even when
billions of empty ranks precede either owner. Products widen before integer
arithmetic. Products of a length and a rank boundary, or of a successor
coordinate and a shard count, are below `2^96`.

Both interval lookup and producing one span take constant time and use
fixed-size metadata. The stream uses constant storage and its total work
is proportional to the number of emitted spans. The Rust API performs no
allocation, and terminal iteration stays exhausted.

## Rust API

The `neural_framework::shard_layout` module provides:

- `BalancedShards::new(length: u64, count: NonZeroU32) -> BalancedShards`.
- `BalancedShards::interval(self, rank: u32) -> Option<Range<u64>>`.
- `BalancedShards::intersections(self, destination: BalancedShards)` returns
  an optional fused iterator of `ShardIntersection` values.

A span exposes `source_rank` and `destination_rank` as `u32`, `global` as
`Range<u64>`, and `source_offset` and `destination_offset` as `u64`.
This is an in-memory planning contract. Checkpoint format, validation and
transport belong to their respective layers.
