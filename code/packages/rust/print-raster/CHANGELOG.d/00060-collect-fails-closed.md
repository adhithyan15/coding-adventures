## [0.1.0] - 2026-12-25

### Changed

- `collect` makes one call past the declared height and returns
  `TooManyRows` if the source has another row, where it used to cut the page
  short silently.

### Fixed

- The scratch row for that call is refused with `TooLarge` if it is longer than
  `max_bytes` (possible only when the height is 0).
- `collect` no longer asks a 0-wide source for every declared row (up to
  u32::MAX of them under raised limits).
