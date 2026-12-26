## 0.11.0 — 2026-06-27 — BA7 scalar real arithmetic + fixed-decimal `PRINT`

BA7 moves Dartmouth BASIC's scalar numeric model onto `f64` while keeping the
remaining integer boundaries explicit:

- Numeric literals, including integer-spelled literals like `42`, now lower as
  `Operand::Float` with an `f64` type hint instead of being silently truncated to
  or preserved as `i64`.
- Expression lowering carries `f64` through scalar arithmetic, `LET`, `IF`,
  `FOR`/`NEXT`, `DEF FN`, and `PRINT`. Scalar variables default to real slots, so
  a backend never sees the same BASIC scalar flip between integer and real
  storage.
- Integer-only boundaries in this scalar slice remained explicit: line numbers,
  `DIM` bounds, the then-`i64` DATA pool, array subscripts/elements, and GOSUB
  return stacks still used `i64`. Array subscripts and integer array elements used E8
  `real_to_int_trunc` when fed a scalar real expression; 0.12.0 moves `DATA` and
  array element storage to `f64`.
- `READ` and `INPUT` still consume integer sources today, then widen into scalar
  `f64` variables with E8 `int_to_real`.
- `PRINT` chooses a new synthetic `__basic_print_real(x: f64)` helper for numeric
  items. This BA7 helper implements whole-valued output by truncating with E8
  `real_to_int_trunc` and delegating to the BA2 digit printer; BA7-2a adds the
  fixed-decimal path for ordinary fractional values, including no-leading-zero
  magnitudes below 1 and negative fractional values. That helper intentionally
  kept a small fractional digit budget to stay within the direct AArch64
  backend's frame limit; full six-significant-digit rounding and `E` notation
  land in 0.13.0.
- Verified by frontend unit tests, backend validator/encoder smokes, and executed
  `lang-aot` matrix programs: `PRINT 42` and `PRINT 6.0 * 7.0` => `42`, plus
  `PRINT 3.14`, `PRINT 1.0 / 4.0`, and `PRINT 0.0 - 2.5` => `3.14`, `.25`, and
  `-2.5` on native / LLVM / WASM / JVM / CLR / VM / JIT.

