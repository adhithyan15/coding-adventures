# NN38e: Absolute-offset dropout masks for the Rust neural framework

The application owns the drop policy and the checkpoint cursor. An absolute
draw index lets a resumed application fill a caller-owned mask without
replaying earlier draws. The same sequence can be split between callers or
resumed at a committed update boundary.

## Interface

```rust
pub fn write_dropout_mask(
    seed: u64,
    first_draw: u64,
    drop_threshold: u64,
    mask: &mut [u8],
) -> Result<u64, MaskError>;
```

Draws are indexed from zero. A request for `mask.len()` draws starts at
`first_draw` and returns the exclusive next draw index. The threshold is
an integer in `0..=2^32`.

1. Refuse `drop_threshold > 2^32` with `MaskError::InvalidThreshold`.
2. Refuse an unrepresentable slice length or exclusive next draw index
   with `MaskError::CursorOverflow`.
3. Write the requested mask only after those checks pass. A refusal leaves
   the entire supplied slice untouched.

An empty slice returns its starting draw, including `u64::MAX`. A nonempty
request can end at exclusive cursor `u64::MAX`; it consumes at most draw
`u64::MAX - 1`. The exclusive cursor never wraps.

## Draw and mask rule

For an absolute index `i`, form
`z = seed + (i + 1) * 0x9E3779B97F4A7C15` using arithmetic modulo `2^64`.
Apply the following SplitMix64 finalizer with logical right shifts and wrapping
multiplication.

```text
z = (z xor (z >> 30)) * 0xBF58476D1CE4E5B9
z = (z xor (z >> 27)) * 0x94D049BB133111EB
z = z xor (z >> 31)
```

Drop when the upper 32 bits of the resulting word are strictly less than
`drop_threshold`. The library writes `0` for drop and `1` for keep. Threshold
zero keeps every position. Threshold `2^32` drops every position. The one-eighth
drop profile sets `drop_threshold = 2^29`, which drops precisely when the top
three bits are zero.

The SplitMix64 state may advance modulo `2^64` even within an admitted interval.
The checked cursor counts draws independently of that state. Adjacent calls
using the same seed and threshold produce the same bytes and final cursor as
one call for the joined interval.

The rule is intended for reproducible model dropout. The writer uses integer
arithmetic and caller-provided memory with no host capability. Applying a mask,
choosing the keep scale, advancing a training checkpoint, and generating model
gradients remain application operations.
