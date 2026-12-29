### Changed

- `api.json` follows the BVM26 revision that settles the items K1 found open.
  20 of the 21 `open_items` are gone; `OQ-i2c-operation-bound` remains, with a
  proposed value, for the owner.
- The driver error kind `out_of_range` is now `reading_out_of_range`, so it no
  longer shares a name with a BVM04h session kind.
- Actuator state: `not_driven` carries `confirmed_ms` and `age_ms`; `open`
  drives the safe state; before `open` and after `close`, state is `closed`.
- Operators record their one input. `zip` and `latest` take a tick and two
  device names.
- `led`: the `pwm_output` handle has a constructor, `brightness_permille` is
  an option required on it, and `safe` may be `off` or `on`.
- Channels carry unit, scale and range; `lsm6dsox` gains gyroscope and
  `die_temperature` channels; `analog` gains `sample` and `voltage`.
- The `sleeper` option is gone: the injected `clock` has `now_ms` and
  `sleep_ms`.

### Added

- Handle, bus, schedule, retry and rule ranges; `transact`; Reading access;
  rule builders `debounce`, `wait_press`, `below_raw`, `follow`, `blink`; the
  deploy result and plan; driver requirements; error fields.
- Invariants `I15`-`I20` (channels and accessors, PWM brightness, clock and
  schedule, operator inputs, driver requirements, handles and bus), tighter
  `I06`, `I09`, `I10`, `I11`, `I12`, and seven more comparisons with the
  spec's tables, each with negative controls.
