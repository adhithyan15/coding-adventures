### Added

- `Job`, `Page`, `PrintInfo`: a typed job with `Job::parse` (the validator's
  own rules) and the canonical `Job::write`.
- `ModelLimits` and `Tape`: every per-model number, passed in by the caller;
  `ModelLimits::QL_800` holds the one model's values. Self-contradicting limits
  are refused everywhere (`QL-MODEL`).
- `QlDecoder`: the printer's half. Events and pages from any chunking, bounded
  by the model, typed sticky errors.
- Properties LG-P1, P2, P4, P5 and QL-P1, P2, P8, P9, P10 with `cfg(test)`-only
  mutants, `tests/no_test_hooks.rs`, `tests/hostile.rs`, fuzz targets for the
  tree and the decoder, and a `thumbv7em-none-eabihf` build in BUILD.

### Changed (breaking)

- `Expectations` has a new field, `model`.
- `table::LINE_BYTES`, `media_pins` and `validator::{MIN_INVALIDATE, MIN_LINES,
  MAX_LINES}` are gone; use `ModelLimits`. `inside_print_area` moved to `model`
  and takes a `Tape`.
