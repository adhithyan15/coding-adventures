# Changelog

## Unreleased

- Added `tests/wrapping_width.rs`: `+%` wraps at 256 for `u8`/`bcd` and 16 for `u4`, run through the Wasm runtime.

## [0.1.0] - 2026-04-18

### Added

- End-to-end Rust Nib-to-Wasm orchestration package.
- Runtime smoke tests for exported functions and `_start`.
