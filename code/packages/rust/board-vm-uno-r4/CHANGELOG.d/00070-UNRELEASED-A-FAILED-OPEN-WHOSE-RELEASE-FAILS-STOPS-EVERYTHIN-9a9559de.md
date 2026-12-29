## Unreleased — a failed open whose release fails stops everything

- BVM22, the failing-open contract. Every open (GPIO, I²C, SPI, UART, CAN)
  undoes a failed backend open with the matching release or close. If that
  undoing fails too, the new `failed_open` helper runs the fault-stop hook
  (every release the backend has) and answers `BoardFault`; the undoing's
  error used to be dropped. An undoing that succeeds returns the open's own
  error unchanged.
- Test: an open whose release fails stops everything, for the GPIO open and
  each bus; the recorder's failing open answers `ResourceBusy`.
