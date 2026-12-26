## [Unreleased] - nightly sweep (toy-gallery)

### Added

- `sweep`: checks fetched files and archives with external decoders only, counts
  the structures they hold and fails on a required one that never occurs.
- A `png` adapter and `--pngtopam`.
- `corpus/`: the pinned manifest of the nightly corpus, its fetch, unpack,
  derive and list scripts, tool version pins, attribution, and 69 committed
  third-party fixtures.
- The `Toy Gallery nightly` workflow.

### Security

- The process runner now refuses any argument list but the tool's own
  constant one.
