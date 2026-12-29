## Unreleased — an ADC read leaves its pin in the safe state

- BVM22, "Unrecorded state". The bridge's `board_vm_uno_r4_adc_read`
  analog-enabled its pin to sample it and left it that way; no handle or
  bitmap records an ADC pin, so nothing released it. The conversion moves to
  a static `adc_sample`, and the read now returns the pin to the safe state
  (`release_pin`: input, no pull, no peripheral function) on every path
  after the enable, answering false if that release fails.
- Test: a source test checks that, after the analog enable, the read's only
  `return` follows `release_pin(pin)` and answers with its result. Negative
  controls (no release, an early return, the release ignored) are killed.
  The bridge compiles against the Arduino Renesas core 1.5.3 and every
  firmware binary links; it has not run on a board.
