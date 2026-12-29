## Unreleased — release_serial_pins

- New `release_serial_pins()`: stops SCI9 and returns D22 (P109) and D23
  (P110) to plain inputs, through the same registers `with_config` set
  (BVM22, "Run-time faults and release"). Off the board it returns
  `UnsupportedTarget` rather than claiming the pins are undriven.
