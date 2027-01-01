# FP01 — Rust conversion to FP16 and BF16

When the target is the canonical FP16 or BF16 format, the Rust
`float_to_bits` conversion rounds the input binary64 value directly
to the nearest target value. Exact halfway values choose the encoding
with an even low significand bit. The existing `fp_convert` entry
point uses the same rule when it decodes a different format to
binary64 before encoding the target.

Preserve signed zero and infinity. Canonicalize NaN to the existing
quiet NaN encoding on cross-format conversion. Values just above the
halfway point between zero and the smallest positive target subnormal
round to that subnormal. Rounding can advance the largest subnormal
to the smallest normal or a normal significand into the next exponent.
At the overflow midpoint, round to infinity. Conversions to FP32 and
same-format copies retain their existing contracts.

Derive the source exponent and significand from the binary64 fields.
The target exponent determines the number of discarded source bits.
Use discarded bits to decide the one rounding step, then carry into
the exponent when the rounded significand crosses a format boundary.
Passing through binary32 can round an input onto a target midpoint and
change the final result.

Verify all adjacent nonnegative finite encodings, including the virtual
successor of the largest finite encoding used for overflow. At each
midpoint compare the midpoint and its neighboring binary64 values for
both signs. Derive target values from the mathematical fields independently
of the implementation. Also check the canonical special-value policy and
representative cross-format inputs. This codec establishes storage
conversion. Backend accumulation profiles and training parity have
separate acceptance gates.
