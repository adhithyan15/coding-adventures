## Unreleased

### Added

- `VirtualBoard::from_scenario`: wire a board and set its faults from text
  (BVM26 F2b). Unknown words and keys are refused, and the text is bounded.

### Changed

- Only a stuck I2C transaction hangs the board; a stuck pin is a failed call.
