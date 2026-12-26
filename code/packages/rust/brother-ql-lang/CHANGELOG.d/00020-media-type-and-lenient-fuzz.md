### Changed (breaking)

- `Expectations.loaded_width_mm` is now `loaded: Option<Loaded>`, the media type
  and width together.

### Fixed

- QL-V5 compared only the width, so die-cut labels as wide as the declared tape
  passed.
- A validator expecting no pages accepted a one-page job (QL-V8).

### Added

- Lenient parsing of the QL table is fuzzed. The header-only mutant test was
  vacuous; it now checks a property that the real validator passes and the
  mutant fails.
