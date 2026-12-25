## [0.43.0] — 2026-10-24 (LANG83 PR6c — non-trapping IEEE f64 arithmetic and `f64_signbit`)

- **`f64_add` / `f64_sub` / `f64_mul` / `f64_div`** ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR6c): the existing
  `emit_fp_binop` (`fadd`/`fsub`/`fmul`/`fdiv d0, d0, d1`; FPCR traps off).
- **`f64_neg` / `f64_signbit`** on the raw bits: `ldr x0,[a]`, then
  `eor x0, x0, x1` with `x1 = 0x8000…` or `lsr x0, x0, x1` with `x1 = 63`.
  A float literal operand is loaded as its `to_bits()` (new
  `load_f64_bits`); an integer literal is refused.
- `op_support`: all six `Lowered`. Tests compare the emitted words with
  `aarch64-encoder`'s (structural; no AArch64 host here).

