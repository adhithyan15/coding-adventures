## Unreleased — options cannot override a builder's own fields

### Fixed

- Builders spread `options` after their own fields, so an options object
  carrying `kind` or a positional field could replace it. That is possible
  at runtime for one parsed from JSON, although the types forbid it. The
  builder's own fields now always win. Key order is unchanged, so scenes
  serialize to the same JSON as before. Found in the REPO01 1b review.

### Verified

- `tests/properties.test.ts`: for all eleven builders, every own field wins
  over a conflicting option, every other option is kept, and
  `JSON.stringify` output is identical to the old construction.
- All 1,181 committed book figures still render byte-identically.
- 69 tests; 100% lines and branches.

