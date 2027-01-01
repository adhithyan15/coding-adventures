# NN41a: Absolute-offset dropout masks for the Go neural framework

An application can fill a caller-owned dropout mask from an absolute draw
index. This gives a resumed trainer the same byte sequence without replaying
earlier draws and lets it partition work at any admitted index.

## Go interface

```go
func WriteDropoutMask(seed, firstDraw, dropThreshold uint64, mask []byte) (uint64, error)
```

Draws are indexed from zero. The requested interval begins at `firstDraw`
and contains `len(mask)` draws. The return value on success is the exclusive
next draw. A nil slice is a zero-length request.

The writer checks the threshold first. A threshold above `2^32` returns
`ErrMaskThreshold`. An exclusive next draw that exceeds `uint64` returns
`ErrMaskCursorOverflow`. Either refusal returns the original `firstDraw`
and leaves every byte of `mask` untouched. In particular, an empty slice
at the maximum cursor is valid, and a nonempty interval can end at that
cursor if its last consumed index is at most `2^64 - 2`.

## Portable draw rule

For index `i`, compute `z = seed + (i + 1) * 0x9E3779B97F4A7C15` modulo
`2^64`. Then apply the SplitMix64 finalizer with logical right shifts and
wrapping multiplication.

```text
z = (z xor (z >> 30)) * 0xBF58476D1CE4E5B9
z = (z xor (z >> 27)) * 0x94D049BB133111EB
z = z xor (z >> 31)
```

Take the upper 32 bits of the final word. Write a byte of `0` when
that word is strictly less than `dropThreshold`; write `1` otherwise.
A zero threshold keeps every position. A threshold of `2^32` drops every
position. A threshold of `2^29` implements the one-eighth drop profile by
dropping precisely when the top three draw bits are zero.

The counter and the draw arithmetic have separate bounds. Draw arithmetic
wraps modulo `2^64` and the returned counter never wraps. For two adjacent
admitted intervals, writing them separately with the same seed and threshold
produces the same bytes and final cursor as writing the whole interval.

The API provides reproducible dropout without accepting host authority.
The application owns the seed and cursor, applies the mask and scaling to
tensors, and decides when to persist its training state.
