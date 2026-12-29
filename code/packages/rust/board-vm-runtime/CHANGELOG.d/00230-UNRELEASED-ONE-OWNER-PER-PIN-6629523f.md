## Unreleased — one owner per pin

- Security round 2, item 3, widened to every pair of owners. A pin has
  one owner: a GPIO handle, an open bus (each of its lines), a PWM or DAC
  output, or an SPI chip select. A GPIO open, bus open, PWM or DAC write or
  chip select that would take a pin another owner holds is refused with
  `ResourceBusy` before the HAL is called. Only the same output may take a
  pin again (a second duty, sample or chip select).
- New `BusKind`, `BusLines` and a required `BoardHal::bus_lines(kind, bus)`
  (no default, like the releases): the pins a bus takes while open.
- Chip selects are recorded before the HAL drives them and held until no
  SPI bus is open; `fault_stop_and_abandon` forgets them.
- `DrivenPins::contains` answers `false` beyond pin 255 instead of
  indexing out of range (a GPIO pin number reaches it now).
- The check (`pin_busy`, out of line) scans the handle table on the
  capability calls that take a pin; the dispatch loop is unchanged.
- P10's "PWM and DAC on one pin" step is now "two PWM duties on one pin";
  a new P10 test checks each second owner of a driven pin is refused and
  the first still released. `tests/pin_owners.rs` covers every ordered pair
  of eight owners on one pin, different pins, a chip select held across a
  keep, a kept GPIO handle blocking the next run's reopen, and `BusLines`.
