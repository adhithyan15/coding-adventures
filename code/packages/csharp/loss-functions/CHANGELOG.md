# Changelog

All notable changes to this package will be documented in this file.

## Unreleased

### Changed

- Port tests from xUnit to zero-dependency `csharp/test-bootstrap` L0 TAP v14 harness.

## [0.1.0] - 2026-04-15

### Added

- Knuth-style literate implementation of MSE, MAE, BCE, and CCE
- Gradient helpers for all four losses, matching the shared math spec
- Validation and epsilon-clamping tests for the regression and cross-entropy paths
