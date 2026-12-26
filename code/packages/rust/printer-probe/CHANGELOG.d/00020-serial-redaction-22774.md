## [Unreleased]

### Security

- The serial number no longer reaches the report when the device ID is NUL
  padded or malformed.
- `Debug` of `UsbFacts` shows byte counts instead of the device ID and status,
  and withholds names that repeat the serial.

### Added

- Fuzz target with panic and allocation budgets (`tests/fuzz_targets.rs`) and
  generated serial-leak tests (`tests/serial.rs`).
