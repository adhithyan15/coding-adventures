## Unreleased — an ADC read may not touch a held pin

- Security round 2, item 4 (INFO). An ADC read analog-enables its pin and
  the port releases it afterwards, so on a pin another owner held (A0 with
  the DAC, A4/A5 with I2C, a GPIO handle's pin) it undrove that owner.
  `adc.read` is now refused with `ResourceBusy` before the HAL is called on
  any pin a GPIO handle, a bus line, a PWM or DAC output or a chip select
  holds. It holds nothing afterwards, so any owner may follow it.
- Tests: `tests/pin_owners.rs` reads after each of the eight owners (refused,
  no HAL call, the owner released), on another pin (read), and takes every
  owner after a read; the Uno R4 release tests add DAC A0, I2C A4 and GPIO
  A1 against a read on real pins.
