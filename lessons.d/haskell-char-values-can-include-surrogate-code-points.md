---
category: Haskell
---

# Haskell Char values can include surrogate code points

`Data.Char.ord` can return values in `0xd800..0xdfff` for a Haskell `Char`.
That means a `String` supplied directly by a caller can contain a surrogate
code point even though the portable HWEB corpus stores only Unicode scalar
values. The HWEB parser checks every original `Char` before normalizing CRLF
and reports the original zero-based `Char` index for the first surrogate.

When a Haskell API promises Unicode scalar text, validate the surrogate range
explicitly; do not infer scalar validity from the `Char` type or from a scalar-
only fixture corpus.
