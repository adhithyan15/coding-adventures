## Unreleased — every pin and bus check reads the compile-time tables

- BVM22 migration step 1. `UNO_R4_PIN_COUNT` (20), computed from the pin
  table at compile time and asserted to be at most 256.
- `DigitalPinDescriptor` gains the GPIO modes (`supports_input`,
  `supports_output`, `supports_pullup`, `supports_pulldown`) and
  `supports_mode`. The RA4M1 has no pull-downs, so `InputPulldown` is now
  refused with `UnsupportedMode`; before, `gpio_open` passed any mode to the
  backend.
- `UnoR4Board` records only its variant. Pin and bus checks read
  `UNO_R4_DIGITAL_PINS` and the variant's bus constants;
  `UnoR4Board::new(target, ..)` is removed (`minima` and `wifi` are
  `const fn`).
- The board issues bus tokens itself (the bus number), and
  `UnoR4Backend::open_i2c`, `open_spi`, `open_uart` and `open_can` return
  `Result<(), HalError>`. Bus tokens were decoded with `token & 0xff`, so a
  token 0x100 was read as bus 0; every token is now narrowed exactly.
- `gpio_write` requires a pin that can drive and `gpio_read` one that can
  read; tokens are narrowed exactly (was `token as u16`). An SPI chip
  select must be a pin that can drive.
- Tests: `tests/p12_pin_and_bus_checks.rs`, exhaustive over every `u16` pin
  and bus number and every `u16` token plus wide tokens, both variants,
  every pin- and bus-taking call, with a backend that records every call.
  Eight negative controls run, each failing it: mode check, GPIO token
  narrowing, bus token masking, bus list, PWM, DAC and ADC flags, and the
  variant's I2C list.
