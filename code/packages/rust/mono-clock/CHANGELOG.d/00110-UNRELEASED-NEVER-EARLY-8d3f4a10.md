## Unreleased — deadlines never early, retry helper

### Fixed

- `Wait::after` could expire up to 1 µs early on a real clock, whose readings
  are rounded down. It now adds one tick for a nonzero duration.

### Added

- `Wait::may_retry` (false for `NoWait` and once expired) and
  `Wait::after_capped` for untrusted timeouts.
- Documented that `StdClock` does not count suspended time on Linux or macOS.
