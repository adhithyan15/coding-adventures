## Unreleased — every line of a bus is tested, not only the first

- `tests/pin_owners.rs` gains `every_line_of_a_bus_is_held_not_only_the_first`:
  for each bus line of the test HAL, including SPI bus 0's third line (its
  SCK, pin 10), a GPIO, PWM or DAC owner on the line and the bus open
  conflict in both orders with `ResourceBusy`, before the HAL is asked.
  The earlier pairs all met on the first line, so a check that only looked
  at the first line survived them (the step 1 re-review's surviving
  `.take(1)` mutation in `free_slot_for`, now killed).
- `a_chip_select_on_any_line_of_an_open_bus_is_refused`: a transfer on
  SPI bus 1 may not use any line of the open SPI bus 0 as its chip select.
- Tests only; no behaviour changes.
