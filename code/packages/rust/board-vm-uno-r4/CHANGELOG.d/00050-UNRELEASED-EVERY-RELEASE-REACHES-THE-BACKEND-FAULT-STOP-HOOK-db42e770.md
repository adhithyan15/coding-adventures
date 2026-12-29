## Unreleased — every release reaches the backend; fault-stop hook

- BVM22 migration step 1, "Run-time faults and release". `UnoR4Backend` gains
  required `release_gpio`, `release_pwm`, `release_dac`,
  `release_led_matrix`, `close_i2c`, `close_spi`, `close_uart` and
  `close_can`. `gpio_close` calls `release_gpio` (it was a no-op); each bus
  close narrows its token by the variant's bus list (`InvalidPin` otherwise)
  and calls the backend's close; `pwm_release` and `dac_release` reach the
  backend for capable pins. Every `*.open` and `gpio_open` that fails
  releases what it touched before returning the error.
- `PIN_COUNT` is `UNO_R4_PIN_COUNT`. `fault_stop` releases every header pin
  with a mode and, on the WiFi, the LED matrix.
- Tests: `tests/release.rs` (failing opens, `fault_stop` on Minima and WiFi, a
  run using PWM, DAC, the matrix and every bus); the P12 tests check every
  release and close. Negative controls (`gpio_close` a no-op, a failing open
  not released, each bus close a no-op, the PWM and DAC releases a no-op, the
  hook skipping the matrix) each fail them.
