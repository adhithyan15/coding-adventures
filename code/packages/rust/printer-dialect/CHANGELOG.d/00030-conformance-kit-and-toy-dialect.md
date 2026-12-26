### Added

- `testing::toy`: `ToyDialect`, a fully specified fake printer language with a
  configurable status model, and `ToyGate`.
- `testing::conformance`: the kit every dialect must pass, with negative
  controls.

### Changed (breaking)

- `Report` has a new field, `model: ModelMatch`: every dialect says whether a
  reply came from the model it drives.
