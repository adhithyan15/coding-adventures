## Unreleased — every pin check reads a crate constant

- BVM22 migration step 1. `ARDUINO_PIN_COUNT`: the highest pin over all
  26 targets plus one, since one `ArduinoBoard` type serves them all.
- `ArduinoBoard::new` returns `None` unless the descriptor equals one of
  `ARDUINO_TARGETS` field for field; the board keeps the constant's index.
  Descriptor fields are public, so a copy of a constant with a wider pin
  list was accepted before.
- `gpio_write` requires a pin that can drive, `gpio_read` one that can
  read; tokens are narrowed with a checked conversion.
- Tests: `tests/p12_pin_checks.rs`, exhaustive on every target. Negative
  controls run: token narrowing, the close check, and descriptor equality.
- This changelog starts here; earlier history is in git.
