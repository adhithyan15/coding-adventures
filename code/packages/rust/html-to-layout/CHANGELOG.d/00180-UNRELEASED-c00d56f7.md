## Unreleased

### Changed

- Compound selectors are split by `css-parser`; this crate no longer
  reconstructs the split from token positions.

### Fixed

- A selector with two type selectors in one compound (`div/**/p`) never
  matches.
