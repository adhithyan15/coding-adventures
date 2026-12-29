## Unreleased: every header pin and both I2C buses on the WiFi (#24247)

- `wifi_firmware` admits D0 to D19 as input, output and input with pull-up,
  writes only a pin that is an output, samples reads, and opens I2C buses 0
  and 1. `gpio_write` now takes whether the pin is an output.
- New `wifi_gpio`: the pins through their `PmnPFS` registers, behind the
  `PfsRegisters` trait, with each mode change read back.
