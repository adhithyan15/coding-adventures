# Changelog - coding-adventures-nib-compiler

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

### Added

- `tests/test_codegen_regressions.py`: end-to-end regression programs for the
  four back-end bugs fixed in ir-to-intel-4004-compiler, each run on the behavioural and gate-level
  4004 simulators with expected values derived from the Nib source semantics.
  `BUILD` now installs the gate-level simulator and its deps.

## [0.1.0] - 2026-04-14

### Added

- End-to-end Nib source to Intel HEX compiler package
- `NibCompiler` facade with `compile_source()` and `write_hex_file()`
- `PackageResult` carrying AST, IR, assembly, binary, and HEX artifacts
- `PackageError` with stage-aware diagnostics
