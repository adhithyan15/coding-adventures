## Unreleased — 2026-12-26 — LANG108: no back end serves an I/O builtin

The JVM concretization pass no longer lists `print_i64`/`write_i64`/`input_i64`/`input_more`: they are lowered before it runs. Tests that fed builtins straight to the BEAM or CIL back ends now call `prepare_module`; the strict typed-scalar CIL input tests became a typed-refusal test; the C `__twig_input_*` peek probe is deleted with the helpers. The CLR peek proof reads only valid lines, because the shared prelude traps on a bad one. The `op_conformance` per-run watchdog is 120 s, up from 30 s: the Wasm float-table case exceeded it under a parallel run.

