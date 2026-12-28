## [0.24.0] — 2026-06-28 — literal string comparison metadata reaches LLVM (LANG-FULL E4)

Literal-only `str_cmp` now folds through the LLVM string metadata pass. The
lowered value follows the shared E4 three-way ordering convention.

