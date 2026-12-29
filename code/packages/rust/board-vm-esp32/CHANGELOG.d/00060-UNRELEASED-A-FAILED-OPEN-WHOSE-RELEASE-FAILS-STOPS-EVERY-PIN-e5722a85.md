## Unreleased — a failed open whose release fails stops every pin

- BVM22, the failing-open contract. `gpio_open` undoes a failed configure
  with `release_gpio`; if that release fails too, the pin may be driven and
  nothing records it, so the HAL now runs its fault-stop hook and returns
  `BoardFault`. The release's error used to be dropped and the open's own
  error returned. A release that succeeds still returns the open's error.
- Test: the recorder's failing configure answers `ResourceBusy`, so the open's
  own error is told apart from the `BoardFault` a failed release turns it
  into; a configure-and-release failure stops every pin.
