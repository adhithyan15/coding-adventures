# Changelog

## Unreleased

- Add focused nil/zero and byte-key/value ownership compatibility checks.

- Added a sorted snapshot cursor with detached key bytes and stable exhaustion.

- Added a separate-chaining byte-key hash map backed by bucket slices and
  DT17 FNV-1a-32, with checked initial bucket capacity, bounded bucket growth,
  sorted copied enumeration, clone and clear operations.
- Added independent raw-byte state histories, forced-collision deletion and
  growth boundary tests, replayable fuzz, and an external module consumer.
