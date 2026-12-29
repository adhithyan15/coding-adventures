## Unreleased — bus opens return no token

- `UnoR4WifiPwmBackend`'s `open_i2c`, `open_spi` and `open_uart` return
  `Result<(), HalError>`: `UnoR4Board` now issues the bus token itself
  (BVM22 migration step 1).
