## [0.26.0] — 2026-06-28 — `f64_sin/cos/ln/exp` LLVM intrinsics (LANG-FULL AL8-trig)

Added `lower_f64_intrinsic` helper and four dispatch arms:
- `f64_sin` → `@llvm.sin.f64`
- `f64_cos` → `@llvm.cos.f64`
- `f64_ln`  → `@llvm.log.f64` (LLVM uses `log` for natural log)
- `f64_exp` → `@llvm.exp.f64`

Each intrinsic is declared with a usage-gated `declare double @llvm.<op>.f64(double)` header
emitted only when the op appears.  All four added to `SUPPORTED_OPS`.

