### Changed

- Tests are built by Vite and run by `node --test` on `dom-env`; Vitest and
  jsdom are gone.

### Added

- Tests for what a user types: markup, empty and binary input, deep nesting
  and an oversized source.
