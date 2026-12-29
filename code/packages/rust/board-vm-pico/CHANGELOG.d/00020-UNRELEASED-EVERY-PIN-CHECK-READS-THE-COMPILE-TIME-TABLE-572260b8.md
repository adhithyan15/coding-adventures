## Unreleased — every pin check reads the compile-time table

- BVM22 migration step 1. `PICO_PIN_COUNT` (29), computed from the pin
  table at compile time and asserted to be at most 256.
- `PicoBoard` records only which of the Pico and Pico W it is. Its pin
  checks read `PICO_DIGITAL_PINS`; `PicoBoard::new(target, ..)` is removed
  (`pico` and `pico_w` are `const fn`), and `digital_pin(pin)` and
  `is_valid_digital_pin(pin, mode)` lose their descriptor argument.
- `gpio_write` and `gpio_read` narrow the token with a checked conversion
  instead of `token as u16`.
- Tests: `tests/p12_pin_checks.rs` (P12), exhaustive, both variants.
  Negative controls run: token truncation and the table lookup each fail
  it. Ignoring the mode check does not: every Pico pin offers every mode,
  so there is nothing for it to refuse.
