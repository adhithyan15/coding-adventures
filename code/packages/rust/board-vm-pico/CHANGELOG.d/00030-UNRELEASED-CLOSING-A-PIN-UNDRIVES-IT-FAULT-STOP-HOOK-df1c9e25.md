## Unreleased — closing a pin undrives it; fault-stop hook

- BVM22 migration step 1, "Run-time faults and release". `PicoBackend` gains a
  required `release_gpio(pin)`; `gpio_close` calls it (it was a no-op), and a
  `gpio_open` whose configure fails calls it before returning the error.
- `PIN_COUNT` is `PICO_PIN_COUNT`. PWM, DAC, matrix and bus releases are
  explicit `Ok`: the port offers none of them.
- `fault_stop` releases every pin with a mode; on a Pico W it leaves
  `PICO_W_WIRELESS_PINS` (GPIO23 to GPIO25, owned by the wireless chip).
- Tests: `tests/release.rs`; the P12 recorder checks the closes. Negative
  controls (`gpio_close` a no-op, a failing open not released, the hook
  touching the wireless pins) each fail them.
