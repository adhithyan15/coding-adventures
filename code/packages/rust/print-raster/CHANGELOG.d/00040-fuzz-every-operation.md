## [0.1.0] - 2026-12-25

### Changed

- The fuzz target drove `fill_rect` only. It is now two: `fuzz_from_rows`
  (any header, limits and bytes into both constructors) and `fuzz_ops` (`set`,
  `fill_rect`, `blit`, `get`, `row`, `next_row` with any buffer length,
  `collect` from real and faulty sources, wrong pixel kinds, `span_mask`).
