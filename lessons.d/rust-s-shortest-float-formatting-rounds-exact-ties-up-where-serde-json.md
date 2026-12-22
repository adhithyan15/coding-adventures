---
category: Rust
---

# Rust's shortest float formatting rounds exact ties up where serde_json rounds to even, so a hand-written JSON writer is not byte-identical at values like 2^-25

Replacing `serde_json` with a hand-written writer, `format!("{x:e}")` looked like
the same shortest round-trip digits as `serde_json` (formatter: `zmij`). It is not
when the exact value lies halfway between two shortest candidates: 2^-25 prints as
`...695313e-8` in Rust and `...695312e-8` in `serde_json`. Six hand-picked vectors
and tens of millions of random bit patterns can all miss it; a sweep over every
exponent with special mantissas found it at once.

Fix: format again with that digit count as a fixed precision (rounds half to even)
and use it if it parses back to `x`. When replacing a serialiser, test floats on
every exponent with tie-prone mantissas, not only random bits, and remember that
`serde_json` without `float_roundtrip` also *reads* floats up to 1 ulp wrong, so
a differential reader test needs that feature on the old side.
