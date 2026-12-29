## Unreleased — a second open or a held chip select is refused; a refused resume is released

- BVM22, "A second open of a live pin or bus". Each handle slot records the
  pin or bus number it was opened on. A GPIO, I²C, SPI, UART or CAN open on a
  pin or bus that an open handle of the same kind holds is refused with
  `ResourceBusy` before the HAL is called (`free_slot_for`, which finds the
  free slot in the same pass). Before, the HAL was asked: on the ports a
  token is the pin or bus number, so a failed second open released the
  first handle's pin while undoing itself, and a successful one aliased it.
- BVM22, "The SPI chip select". `spi.transfer` refuses, with
  `ResourceBusy` and before the HAL, a chip-select pin an open GPIO handle
  holds: the bus's close undrives its chip selects, which would undrive the
  pin under the handle.
- BVM22, "A resumed run refused before it starts". `run_module_slice`
  revalidates on every slice. A resumed run (a cursor that is not fresh)
  that fails validation is now over: it is released like a fault and its
  cursor reset, and the answer is `ValidationFailed` (or `CleanupFailed` if
  the release fails). A new run that fails validation still changes
  nothing. Before, the paused run's handles stayed held with a cursor
  pointing into a module that no longer validated.
- This touches the capability `call` paths of the five opens (one scan of
  the handle table, which they already made) and `spi.transfer`; the
  interpreter's dispatch loop is unchanged.
- Tests: P10 gains the double-open test (same run and across runs with
  keep, for each kind) and the refused-resume test; a lib test for the chip
  select (held, free, the SPI bus's own number, a closed GPIO handle's pin);
  two validation tests now expect a refused resume to reset its cursor.
