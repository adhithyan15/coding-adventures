## Unreleased — first fake peripherals (BVM24, BVM26 item F1)

- `FakeBus`: four I2C buses, 48 pins, one injected `Timebase`, and the narrow
  `PeripheralBus` trait, including `release` for GPIO and PWM outputs.
- Register-level `Bme280` and `Lsm6dsox` with seeded physical scenarios.
- `ScriptedPart` (register map or exact transaction script), `Button`, `Led`,
  `AnalogSource`, and caller-written `I2cTarget`s.
- `FaultPlan`: NACK on address or data, arbitration lost, stuck bus, clock
  stretch, wrong chip id, out-of-range values, blank calibration, never ready,
  unplug and replug, power cycle, board reset.
- Outputs are undriven, low, high or PWM, and every release is recorded.
