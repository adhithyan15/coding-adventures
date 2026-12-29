## Unreleased — the buses report their lines

- `bus_lines` answers each listed bus's pins from the variant's descriptor
  tables (I2C SDA/SCL, SPI COPI/CIPO/SCK, UART TX/RX, CAN TX/RX), so the
  runtime refuses a GPIO handle on D11–D13 under the header SPI bus, on
  D18/D19 (A4/A5) under the header I2C bus, on D0/D1 under the header
  UART, and SPI and CAN together (both use D13), in either order.
- Tests: the lines match the descriptors on both variants, and every
  cross-owner pair above (plus chip select and PWM against GPIO) is
  refused before the backend is asked. The release test opens SPI and CAN
  in separate runs.
