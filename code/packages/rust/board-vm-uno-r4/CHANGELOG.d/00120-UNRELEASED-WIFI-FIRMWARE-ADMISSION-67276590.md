## Unreleased: wifi firmware admission

### Added

- `wifi_firmware`: what the Uno R4 WiFi firmware allows beyond the pin
  tables (GPIO on D13 only, the header I2C bus only, how a failed `Wire` call
  reads). The firmware and the virtual board share it.
- `UnoR4Backend::supports_led_matrix` (default `true`).
