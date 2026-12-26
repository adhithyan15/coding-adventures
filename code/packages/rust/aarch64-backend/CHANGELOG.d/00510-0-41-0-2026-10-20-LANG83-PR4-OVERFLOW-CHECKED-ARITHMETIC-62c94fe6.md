## [0.41.0] — 2026-10-20 (LANG83 PR4 — overflow-checked arithmetic)

- **`i64_add_ovf` / `i64_sub_ovf` / `i64_neg_ovf`**
  ([LANG83](../../../specs/LANG83-iir-standard-operation-registry.md) PR4):
  `adds` / `subs` / `negs`, whose V flag is set exactly on signed overflow,
  then `b.vc` over `movz w0, #5; bl __twig_trap; udf` (`Trap.Overflow`), then
  the store.
- **`i64_mul_ovf`:** `mul` (low half) and `smulh` (high half); the product
  fits exactly when `hi == lo ASR 63`, so `cmp x9, x2, asr #63; b.eq` skips the
  trap.
- Both are matched by full name ahead of the wrapping prefix arms; the result
  is stored only after the check. `op_support`: all four `Lowered`.
- Structural tests compare the emitted words with `aarch64-encoder`'s own
  encodings; the full sequences were disassembled with `llvm-mc` to confirm
  them. There is no local AArch64 execution; the macOS ARM64 CI leg runs it.

