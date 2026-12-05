# Changelog — coding_adventures_pixel_container

## Unreleased

### Changed

- Migrated unit tests off `package:test` onto `coding_adventures_test_bootstrap` (`Suite`, `runMain`, `expect`, TAP v14), and added `BUILD_windows` and `.gitignore`.

## 0.1.0 — 2026-07-12

### Added

- Initial pure-Dart IC00 `PixelContainer` and `ImageCodec` implementation.
- Checked RGBA8 construction, pixel access, mutation, fill, copy, and equality.
- Top-level parity helpers and codec-contract tests.
