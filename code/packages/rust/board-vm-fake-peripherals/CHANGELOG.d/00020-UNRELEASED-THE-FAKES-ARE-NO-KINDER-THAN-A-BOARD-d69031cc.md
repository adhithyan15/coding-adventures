## Unreleased — the fakes are no kinder than a board

- Faults a part or pin cannot act out are refused (`AttachError`), and
  `took_effect` / `pin_took_effect` count what each rule changed. `connect`
  and `set_pin_faults` now return `AttachError`.
- `StuckBus` and `BoardReset` apply even when a NACK rule fires too.
- A part unplugged or power-blinked inside a transaction gives `AddressNack`
  or `DataNack` while it owes an acknowledge, and **success with 0xFF** while
  it is being read; `i2c_events` and `timed_took_effect` let a test see it. A
  write-then-read clocks the second address byte. A board reset gives
  `BoardReset`; a failed transaction's read buffer is 0xFF.
- `part_mut` is replaced by accessors by concrete type, so a part cannot be
  swapped past the fault check.
- `pin_events` and `dropped_events` take `&mut self` and run a due reset.
- Clock arithmetic saturates; an empty replay and `h4`/`h5` outside 12 bits
  are refused; `BUILD` says when coverage is not measured.
- Every failed transaction leaves its read buffer 0xFF, including ones that
  reach no part.
- Also refused: an unplug window of no length (panic), a zero clock stretch
  and the real chip id (`EmptyRule`). `I2cTarget` gains `chip_id`.
- `connect` keeps a pin's existing plan, or returns `PinHasFaults`.
- `NeverReady` counts only when a status or data read saw a result held back;
  an idle BME280 no longer reads "measuring" under it.
- A stuck LSM6DSOX holds its old sample in the output registers instead of
  showing live data.
- A timed unplug is refused on a part that takes no power cycle (a script).
