## Unreleased — a failed open whose release fails stops every pin

- BVM22, the failing-open contract. `gpio_open` undoes a failed configure
  with `release_gpio`; if that release fails too, the HAL runs its
  fault-stop hook and returns `BoardFault` instead of dropping the release's
  error. A release that succeeds still returns the open's own error.
- Test: as for the ESP32, with the recorder's configure failure answering
  `ResourceBusy` so the two answers differ.
