## 0.14.0 — 2026-06-27 — `array<f64>` element support (LANG-FULL BA7)

Native aarch64 arrays now accept `f64` element types in `alloc_array`,
`array_get`, and `array_set`. The layout remains the E5 8-byte
length-prefixed block; f64 elements ride those slots as raw IEEE-754 bits, and
later floating-point operations load them through the existing FP path.

- Keeps the same explicit unsigned bounds checks and `udf #0xDEAD` trap behavior
  from E5.
- Retains fixed 8-byte native array elements and rejects non-8-byte types.
- Verified by `aarch64-backend` unit tests and the BASIC BA7 matrix cell that
  stores fractional `DATA` through `array<f64>` on the native column.

