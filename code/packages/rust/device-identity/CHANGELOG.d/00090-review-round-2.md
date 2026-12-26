## [Unreleased]

### Security

- Only full-width letters and digits are made plain, so a full-width colon or
  semicolon no longer splits a value.

### Fixed

- A response whose announced length ends inside a key is truncated, not
  `Malformed`.
