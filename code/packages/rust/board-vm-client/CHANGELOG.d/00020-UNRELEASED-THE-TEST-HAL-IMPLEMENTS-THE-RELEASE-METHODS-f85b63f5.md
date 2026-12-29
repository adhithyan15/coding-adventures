## Unreleased — the test HAL implements the release methods

- BVM22 migration step 1. The in-crate `ResetHal` implements the runtime's new
  required release methods and `PIN_COUNT`. The software-stack oracle now
  expects a halted `gpio.open` run to close its pin (a halt without keep
  releases). No change to the client.
