## [Unreleased]

### Fixed

- Handle `one-of` slots in preview dummy props, using the first declared
  member so generated hosts receive a value from the closed set. Restores
  compilation against the new `SlotType::OneOf` variant.

