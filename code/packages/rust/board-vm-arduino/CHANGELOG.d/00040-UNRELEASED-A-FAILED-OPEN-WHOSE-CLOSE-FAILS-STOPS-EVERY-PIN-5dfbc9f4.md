## Unreleased — a failed open whose close fails stops every pin

- BVM22, the failing-open contract. `gpio_open` undoes a failed backend open
  with `gpio_close`; if that close fails too, the HAL runs its fault-stop
  hook and returns `BoardFault` instead of dropping the close's error. A
  close that succeeds still returns the open's own error.
- Test: on every Arduino target, an open-and-close failure answers
  `BoardFault` and closes the pin, then every pin the fault-stop hook closes.
  The recorder's failing open now answers `ResourceBusy`.
