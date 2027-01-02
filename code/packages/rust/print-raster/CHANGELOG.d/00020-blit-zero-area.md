## [0.1.0] - 2026-12-25

### Fixed

- `blit` returns at once when the clipped width is zero. Before, a page 0 dots
  wide (which holds no bytes, so it may be billions of rows tall under raised
  limits) made `blit` walk every row.
