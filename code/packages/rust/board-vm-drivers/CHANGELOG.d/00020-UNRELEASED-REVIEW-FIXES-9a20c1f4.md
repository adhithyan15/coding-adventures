## Unreleased — review fixes to D1

- The bytecode emitter is `emit` (it was never committed as `compile.rs`).
- LSM6DSOX reads `STATUS_REG` with the data and is `not_ready` without a new
  sample; an all-zero sample is no longer refused.
- A BME280 ADC field of all ones is `malformed_reading`.
- `Session::link_mut` forgets the uploaded module; `Session::link` reads it.
- `ResourcePlan` owns its board table, so `Session` has no lifetime.
- Builds on targets without atomics.
- A board whose upload cap is below the driver's largest module is
  `unsupported_board` at `open`.
- An LSM6DSOX status byte with any of bits 7:3 set is `malformed_reading`.
