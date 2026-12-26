## [Unreleased]

### Added

- `parse_bos`, `Tree` and `Schema`.

### Changed

- **Breaking:** descriptor trees are returned as `Tree` (records through
  `expose()`); `CAPABILITY` is private.

### Security

- A cut inside a repeated serial number no longer prints most of it.
- `Debug` of a parsed tree shows byte runs, including a BOS container ID, by
  length only.
- Device-id text loses line separators and bidirectional controls.
- Test fixtures use made-up device identities.
