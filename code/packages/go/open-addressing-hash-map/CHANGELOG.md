# Changelog

## Unreleased

- Add focused nil/zero and byte-key/value ownership compatibility checks.

- Added a sorted snapshot cursor with detached key bytes and stable exhaustion.

- Added a distinct Go 1.26 byte-key open-addressing hash map using DT17
  FNV-1a-32, linear probing, tombstone deletion/reuse, bounded capacity,
  checked full-table insertion and sorted copied snapshots.
- Added independent raw-byte model histories, forced-collision and resize
  controls, replayable fuzz, and an external three-implementation consumer.
