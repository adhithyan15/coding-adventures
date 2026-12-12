# Changelog - coding-adventures-intel-4004-ir-validator

All notable changes to this package will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/test_validator.py`).

## [0.1.0] - 2026-04-14

### Added

- Split the Intel 4004 IR feasibility checks out of the compiler package
- `IrValidationError` and `IrValidator`
- Full migrated validator test coverage
