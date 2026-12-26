## [Unreleased]

### Added

- `parse_device_id_text` (the unframed `KEY:VALUE;` grammar) and
  `is_serial_key`; `device-identity` delegates to them.

### Security

- `SER`, `S/N` and `SERIAL` are now redacted as serial-number keys too.
