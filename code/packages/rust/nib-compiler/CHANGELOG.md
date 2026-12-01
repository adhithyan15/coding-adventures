# Changelog

## Unreleased

- Added `tests/codegen_regressions.rs`: IR-to-simulator regression tests for the stale-carry fix. Nib source cannot yet exercise the other three codegen bugs in this lane (no `if`/`for`/`&`/`SUB` lowering), documented in the test module.

- Initial Rust port of the end-to-end Nib compiler.
