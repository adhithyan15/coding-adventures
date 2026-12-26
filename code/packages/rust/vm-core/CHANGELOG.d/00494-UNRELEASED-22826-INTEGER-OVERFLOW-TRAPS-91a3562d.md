## Unreleased — #22826 — integer overflow traps

- **Breaking (LANG83 A1, LANG107 §3.5):** `add`, `sub`, `mul`, `neg`, `div`, `shl` and `shr` at hints `i64`, `any`, `u64`, `i8`, `i16`, `i32` now return `VMError::Trap { kind: "Trap.Overflow" }` when the exact result leaves the type, on `MIN / -1`, or on a shift amount outside `0..=N-1`. Before, a debug build panicked, a release build wrapped, and shift amounts were clamped.
- The dynamic builtins `+`, `-`, `*` trap on i64 overflow the same way (they wrapped).
- `shl`/`shr` of a non-integer operand is now `VMError::TypeError` (it was read as 0).
- Unchanged: `u4`/`u8`/`u16`/`u32` and the `u8_wrap` mode still wrap (until `int_*_wrap` exists); a zero divisor is still `VMError::DivisionByZero`. A `u32` product above 2^63 no longer panics in debug builds.
- New module `int_ops`: the one table of integer semantics, shared with `jit-core`.
- Tests: `tests/overflow_trap.rs` (each op at the edges of each width) and `int_ops::tests`.
