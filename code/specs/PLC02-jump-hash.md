# PLC02 — `jump-hash`

Parent: [PRN00](PRN00-composable-print-stack.md). Sibling of
[PLC00](PLC00-consistent-hash-ring.md). Status: **build**, milestone 3.

## Purpose and layer

Map a 64-bit key hash to a bucket in `0..n` with no memory, moving `1/n` of keys
when `n` grows by one. For numbered shards only: buckets cannot be named, and
only the last can be removed. It is not for a set of devices.

## API

```rust
pub const MAX_BUCKETS: u32 = 1 << 31;
pub fn jump(key: u64, buckets: u32) -> Result<u32, JumpError>;
pub enum JumpError { NoBuckets, TooManyBuckets }
```

The Lamping and Veach loop, in integers:

```text
b = 0; j = 0
while j < buckets:
    b = j
    key = key * 2862933555777941757 + 1          (wrapping)
    j = ((b + 1) << 31) / ((key >> 33) + 1)
return b
```

The divisor is at most `2^31`, so `j >= b + 1`: the loop strictly advances and
terminates. With `b < 2^31` the numerator fits in 64 bits. The published
reference computes the quotient in `f64`; rounding may differ in rare cases, so
**bit compatibility with floating-point implementations is not promised**. The
expected number of iterations is about `ln n`.

## Build facts

`no_std`, no `alloc`, `#![forbid(unsafe_code)]`, no dependencies.
`required_capabilities.json`: `[]`. No fake. The caller hashes its own key.

## Properties and tests

| ID | Property | Mutant |
|---|---|---|
| JH-P1 | result is below `buckets` | returns `j` |
| JH-P2 | `jump(k, n+1)` equals `jump(k, n)` or `n` | reseeds by `n` |
| JH-P3 | `jump(k, 1) == 0` | off by one |
| JH-P4 | fixed corpus of 100,000 keys over 10 buckets: each within 5% of 10,000 | weak multiplier |

E4: random `(key, buckets)`, 1,000,000. Hostile: 0, `MAX_BUCKETS`,
`MAX_BUCKETS + 1`, `key = u64::MAX`. E5: bounds, overflow freedom and strict
progress are Warrant candidates; JH-P2 for small `n` a DRAT-checked miter
fallback (`proved-over-model`). Coverage 100% is expected; floor 95%.
