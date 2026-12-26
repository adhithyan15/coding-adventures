## Unreleased — LANG83 PR7b — native runtime digit helpers

- **`__twig_f64_digits(int64_t bits)` / `__twig_f64_exp10(int64_t bits)`** in
  `runtime/twig_runtime.c`: the shortest round-trip significand `D` (no
  trailing zeros) and the exponent of its leading digit, 0 for ±0, ±Infinity
  and NaN. Both run `twig_f64_digits`, the core `__twig_write_f64_*` print
  from, so the native backends' `f64_digits` / `f64_exp10` share it. Checked
  against host `python3` on 122 108 values (every power of two, the
  subnormal and finite edges, random bit patterns and short decimals) under
  ASan/UBSan.
- The runtime helpers are named `__twig_f64_digits` / `__twig_f64_exp10`, in
  the runtime's own namespace. An `__iir_` name would have interposed on
  iir-to-llvm's module-local 3-argument `@__iir_f64_digits` in any LLVM
  program that links this runtime (found in security review).

