## Unreleased

### Fixed

- Integer ADD/SUB (immediate) on register 31 now uses SP (#22980), through
  `aarch64-simulator`. The two new error variants of that crate are mapped to
  existing ones.
