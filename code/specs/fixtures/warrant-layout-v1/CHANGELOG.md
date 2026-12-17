# Changelog

## [1.0.0] - 2026-12-17

### Added

- 120 frozen inputs:
  - 9 copies of real specs;
  - 2 profile documents;
  - 61 `warrant-syntax-v1` sources;
  - 48 hand-written edge cases.
- Rust's answers in `expected.json`, from `code/programs/rust/warrant-layout-dump`.
- Edge cases at the boundaries that planted Go-reader bugs would otherwise slip through:
  - a `--` comment ending a line;
  - a tab as the first byte of the file;
  - indentation exactly at the depth limit, and one level past it.
