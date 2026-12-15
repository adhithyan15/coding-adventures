# Changelog

## Unreleased

- `bcd +%` is refused by the type checker (NIB00 N3, `nib.E03-operator-type`);
  the test that asserted it wraps at 256 now asserts the refusal.
- Added `tests/wrapping_width.rs`: `+%` wraps at 256 for `u8`/`bcd` and 16 for `u4`, run through the Wasm runtime.

## [0.1.0] - 2026-04-18

### Added

- End-to-end Rust Nib-to-Wasm orchestration package.
- Runtime smoke tests for exported functions and `_start`.
