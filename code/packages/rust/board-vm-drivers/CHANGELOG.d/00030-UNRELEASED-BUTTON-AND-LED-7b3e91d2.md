### Added

- `Button` (`open`, `read`, `close`) and `Led` (`open`, `set`, `close`,
  `state`, `last_commanded`) on GPIO and PWM pins (BVM26 D2a).
- `RunMode`: a lamp's modules keep their pin after halting.
- While an actuator is open, the session refuses every other transaction.

### Changed

- `BoardLink::run` takes a `RunMode`.
- `Value` has `Bool`; `DeviceError` has `pin`; `emit::Module::target` is a
  `Target`; `BoardProfile` has `pwm_bits` and `latch_before_direction`.
