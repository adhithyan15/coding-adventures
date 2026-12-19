# Changelog

## Unreleased

- NIB00 N17 (#21520): the IR stage uses `try_compile_nib`, so a construct the IR compiler refuses (`hi`, which needs a shift) is a `PackageError` at stage `ir-compile` instead of a panic.  Behaviour for programs that compiled is unchanged.  `tests/n17_builtins.rs` runs `lo`, `widen` and `digit` on the WASM runtime on boundary values and pins the `hi` refusal.

- Tests (#21481): test programs that declared only `answer` or `f` gained an empty `main` (NIB00 N11: `nib.E20-no-main`).

- `bcd +%` is refused by the type checker (NIB00 N3, `nib.E03-operator-type`);
  the test that asserted it wraps at 256 now asserts the refusal.
- Added `tests/wrapping_width.rs`: `+%` wraps at 256 for `u8`/`bcd` and 16 for `u4`, run through the Wasm runtime.

## [0.1.0] - 2026-04-18

### Added

- End-to-end Rust Nib-to-Wasm orchestration package.
- Runtime smoke tests for exported functions and `_start`.
