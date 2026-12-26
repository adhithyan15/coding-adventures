## [0.39.0] — 2026-08-28 (mixed numeric/string DATA)

`DATA`, `READ`, and `RESTORE` now preserve one source-ordered stream containing
both numeric and string values. The compiler materialises parallel kind,
`array<f64>`, and `array<str>` pools with one shared read pointer. Each `READ`
checks the next runtime kind before loading the target's typed pool, supports
numeric and string scalars and arrays, and traps on a type mismatch or when the
program reads past the pool. `RESTORE` rewinds the shared pointer, so both value
representations restart together.

The mixed scalar/array/rewind program runs through NativeAOT, LLVM, WASM, JVM,
VM, and JIT locally; the unified matrix supplies the real CLR execution in CI.
JIT tests also execute the mismatch trap rather than only inspecting IIR.

