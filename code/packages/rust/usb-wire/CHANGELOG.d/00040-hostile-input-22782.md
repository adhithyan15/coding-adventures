## [Unreleased]

### Added

- `parse_configuration`, `parse_configuration_tolerant`, `parse_other_speed`
  and `MAX_INTERFACES`: USB00's limits and its ignore-trailing-bytes rule.
- `IdError::TooLong` and `id::MAX_INPUT_BYTES`: device-id text over 65,535
  bytes is refused.
- Hostile-input tests, numbered properties with failing mutants, a no_std
  build in BUILD.

### Changed

- **Breaking:** `CONFIGURATION` and `TOLERANT` are no longer re-exported at the
  crate root; read device bytes with the parsers above.
- **Breaking:** `BOS` refuses records that are not device capabilities.

### Security

- A device-id length shorter than the bytes received no longer exposes a
  serial number repeated in another field.
- Merged `Serials` respect the 32-value cap and fail closed.
