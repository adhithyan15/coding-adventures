## Unreleased: control tables and name validation

### Added

- `control/v1` definitions compile to enums and a `const` table.

### Security

- A crafted state or event name could add Rust code to the generated module.
  Names outside `state_machine::names` are now refused (`InvalidName`), and
  the generator checks each one again before writing it (#22776).

### Fixed

- Bidirectional control characters in literal data are written as `\u{..}`;
  rustc rejects them raw, so the generated module did not compile.

### Changed

- Declares `required_capabilities.json`: the library needs no capabilities.
