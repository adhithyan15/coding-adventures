## Unreleased — every pin check reads the compile-time table

- BVM22 migration step 1. `ESP32_DEVKIT_V1_PIN_COUNT` (40): the pin
  table's highest GPIO plus one, computed from the table at compile time
  and asserted to be at most 256.
- `Esp32Board` no longer holds a target descriptor; its pin checks read
  `ESP32_DEVKIT_V1_DIGITAL_PINS` directly. `digital_pin(pin)` and
  `is_valid_digital_pin(pin, mode)` lose their descriptor argument, and the
  constructor is a `const fn`.
- `gpio_write` and `gpio_read` narrow the token with a checked conversion.
  Before, `token as u16` read token 0x1_0002 as GPIO2.
- Tests: `tests/p12_pin_checks.rs`, exhaustive over every `u16` pin in
  every mode and every `u16` token plus wide tokens, with a recording
  backend. Negative controls run: ignoring the mode/reserved check, the
  token narrowing, or the output flag on write each fail it.
