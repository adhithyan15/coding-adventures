## Unreleased — 2026-12-26 — LANG108: a JVM program that prints keeps 64-bit integers

Fixed silent wrong output. The I/O forms are lowered to core prelude calls before JVM scalar concretization, so nothing kept a printing module at i64: ALGOL `a := 100000; print(a * a)` printed `1410065408`. A module that holds or calls a `__prelude_*` function with an i64 parameter or result is now wide; the rule reads the declared types, not a name list. The Wasm, CIL, BEAM and LLVM passes were not affected. New `lang_matrix` row and unit test.
