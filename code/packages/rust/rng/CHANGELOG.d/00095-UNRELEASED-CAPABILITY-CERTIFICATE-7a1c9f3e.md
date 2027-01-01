## Unreleased — capability certificate and documentation build

### Added

- `effect_certificate.json` (no declared effects) and the generated
  `capabilities` module; `BUILD` re-verifies both.
- `BUILD` runs fmt, clippy, rustdoc with warnings denied and release tests.

### Fixed

- Rustdoc errors: table headers read as links, unresolved `next_u32` links and
  a public link to a private item.
