## [0.20.0] — 2026-06-27 — literal string index OOB traps (LANG-FULL E4)

Direct-literal `str_index` now preserves the E4 trap contract when the index is
statically out of range. Instead of rejecting the module during lowering, LLVM
emits `call void @llvm.trap()` so the matrix can prove `(string-ref "ABC" 3)`
fails at runtime.

