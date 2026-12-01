# Changelog

## Unreleased

- `compile_source` now returns an error for constructs `nib-ir-compiler` cannot compile (`if`, `for`, `&`, ...) instead of compiling a program with them silently removed; added `tests/failclosed.rs`.
- Added `tests/codegen_regressions.rs`: IR-to-simulator regression tests for the stale-carry fix. Nib source cannot yet exercise the other three codegen bugs in this lane (no `if`/`for`/`&`/`SUB` lowering), documented in the test module.

- Initial Rust port of the end-to-end Nib compiler.
