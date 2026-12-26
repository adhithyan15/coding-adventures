## [Unreleased] — seeded random lives

### Added

- `tests/random_lives.rs`: faults, crashes, power cuts and rot one after
  another on one medium, against a model of what the caller was told. A
  damaged superblock is refused even by salvage.
