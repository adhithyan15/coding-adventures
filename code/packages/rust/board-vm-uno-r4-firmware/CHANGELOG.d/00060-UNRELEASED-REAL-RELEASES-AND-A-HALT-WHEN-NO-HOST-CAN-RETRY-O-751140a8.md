## Unreleased — real releases, and a halt when no host can retry one

- BVM22 migration step 1, "Run-time faults and release". The WiFi LED backend
  undrives D13 on `release_gpio` (`UnoR4WifiLed::release`) and blanks the
  matrix on `release_led_matrix`. The PWM bridge backend releases through new
  bridge functions: `board_vm_uno_r4_pin_release`, `_pwm_release`
  (`pwm->end()` then the pin), `_dac_release` (`R_DAC_Stop`, `R_DAC_Close`,
  then the pin), `_i2c_close` (`Wire.end()`, then SCL and SDA) and
  `_spi_close` (`SPI.end()`, the SPI pins and every chip-select pin used);
  `close_uart` drops the UART and undrives pins 22 and 23. The C++ compiles
  only with the Arduino Renesas core and was not built in this change.
- The hostless runners (embedded blink, ejected programs) call the port's
  fault-stop hook when a release fails, and `FirmwareSmokeError::must_halt`
  tells the image to halt; both binaries now halt instead of looping.
  Before, a failed pre-run reset was retried on the next loop.
- Tests: the three failed-release tests check the hook ran, the image must
  halt, nothing ran while the release was pending, and a healthy retry runs
  the program; the smoke and ejected cycles expect the budget stop to release
  the pin. Negative controls (no hook after an in-run or a pre-run release
  failure, `must_halt` always false) each fail them.
