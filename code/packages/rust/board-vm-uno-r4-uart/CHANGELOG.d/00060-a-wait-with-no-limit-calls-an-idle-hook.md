- `UnoR4WifiSerialUart::new` and `with_config` take an `idle: fn()`, and
  `receive` calls it before every status poll of a `Wait::Forever`, never of a
  bounded wait. The firmware passes a clock read, so time is not lost while the
  board waits for its host (#24261).
