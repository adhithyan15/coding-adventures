## Unreleased — closing a pin undrives it; fault-stop hook

- BVM22 migration step 1, "Run-time faults and release". `Esp32Backend` gains
  a required `release_gpio(pin)` that returns a pin to the safe state.
  `gpio_close` calls it (it was a no-op), and a `gpio_open` whose configure
  fails calls it before returning the error.
- `PIN_COUNT` is `ESP32_DEVKIT_V1_PIN_COUNT`. PWM, DAC, matrix and bus
  releases are explicit `Ok`: the board offers none of them.
- `fault_stop` releases every pin with a mode except the transport pins,
  `ESP32_DEVKIT_V1_TRANSPORT_PINS` (GPIO1 and GPIO3, UART0).
- Tests: `tests/release.rs`; the P12 recorder checks the closes. Negative
  controls (`gpio_close` a no-op, a failing open not released, the hook
  releasing the transport pins) each fail them.
