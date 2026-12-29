### Changed

- `configure_gpio` answers `ResourceBusy` on a pin a PWM channel holds, and
  `release_gpio` leaves such a pin to `release_pwm`.
