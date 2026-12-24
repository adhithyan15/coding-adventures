## Unreleased — symbols now scan

### Fixed

- No symbol of any size could be read by a scanner. Corrected: the RS block
  table (32x32 to 64x64), data codeword order, Utah bit order, boundary wrap,
  corner patterns, unused-corner fill, the right-hand clock and the per-region
  frames of multi-region symbols.
- 144x144: check codewords are now interleaved starting at block 8.
- Removed a duplicated 22x22 row from the size table.

### Added

- `tests/reference_symbols.rs`: module-level comparison of all 30 sizes with an
  independent implementation, plus three scanner-verified golden symbols.

### Changed

- Border unit tests no longer assert the old, wrong clock pattern. Encoded
  module grids differ from 0.2.0 for every input.
