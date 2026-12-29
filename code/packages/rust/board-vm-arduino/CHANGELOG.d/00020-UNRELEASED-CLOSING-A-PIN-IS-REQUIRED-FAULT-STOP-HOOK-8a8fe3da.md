## Unreleased — closing a pin is required; fault-stop hook

- BVM22 migration step 1, "Run-time faults and release". `ArduinoBackend`'s
  `gpio_close` has no default any more: a no-op close left a closed output
  driving. A `gpio_open` that fails closes the pin before returning the
  error. `PIN_COUNT` is `ARDUINO_PIN_COUNT`; PWM, DAC, matrix and bus
  releases are explicit `Ok` (the port offers GPIO and time only).
- `fault_stop` closes every pin with a mode, except D0 and D1 on the boards
  whose host link is the USB-to-serial bridge there
  (`serial_transport_on_d0_d1`: Uno R3, Nano, Pro Mini, Mega 2560).
- Tests: `tests/release.rs`. Negative controls (a failing open not closed,
  the hook touching D0 and D1) each fail it.
