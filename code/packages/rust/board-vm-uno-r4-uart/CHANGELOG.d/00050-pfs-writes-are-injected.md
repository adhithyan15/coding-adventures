### Changed

- `UnoR4WifiSerialUart::new`, `with_config` and `release_serial_pins` take
  the pin function register write as an argument, so the crate has no PFS
  unlock sequence of its own and the firmware's, which masks interrupts, is
  the only one (#24257). The `Default` impl is gone.
