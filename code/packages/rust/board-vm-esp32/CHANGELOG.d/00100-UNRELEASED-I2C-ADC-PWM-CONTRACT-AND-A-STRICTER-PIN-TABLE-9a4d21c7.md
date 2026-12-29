### Added (BVM28 step E1)

- Backend traits `Esp32I2cBackend`, `Esp32AdcBackend` and `Esp32PwmBackend`,
  with `Present` and `Absent` slots on `Esp32Backend`; `Esp32Board` checks
  every pin, bus, address and transfer length before the backend hears of it,
  and computes `FEATURES` from the slots.
- `ESP32_DEVKIT_V1_I2C_BUSES` (bus 0 on GPIO21 and GPIO22) and
  `esp32_device_descriptor_for_features`.
- P12 over every pin, bus, token and length, and release-fault tests.

### Changed

- `Esp32Backend` implementations must name three slot types.
- The strapping pins 0, 5, 12 and 15 have no mode; GPIO2 is output and PWM
  only; GPIO34 and 35 are inputs without pulls; GPIO36 and 39 are ADC only;
  ADC is offered on ADC1 pins only.
- No image drives I2C, ADC or PWM yet.
