## Unreleased — a reopen of a kept pin is told why it is busy

- As on the device: a run refused with `ResourceBusy` after it started
  holding an earlier run's kept handles or outputs is answered with
  `KEPT_BUSY_MESSAGE` (the device's words, repeated here because this
  crate does not depend on the device; each crate's test pins the text),
  code `INVALID_PROGRAM`. A `ResourceBusy` with nothing kept says
  "resource busy" instead of "runtime rejected program".
- Test: `a_reopen_of_a_kept_pin_is_told_why_it_is_busy`.
