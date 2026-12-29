## Unreleased — the fault-stop hook reports a failed release

- `fault_stop` returns whether every release (GPIO, PWM, DAC, each bus, the
  LED matrix) succeeded; it still attempts every one after a failure.
  `fault_stop_tries_every_release_when_every_release_fails` now checks the
  `false` answer, and the success tests the `true` one.
