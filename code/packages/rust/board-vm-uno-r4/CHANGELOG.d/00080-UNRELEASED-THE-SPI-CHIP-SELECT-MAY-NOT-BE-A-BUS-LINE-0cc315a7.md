## Unreleased — the SPI chip select may not be a bus line

- BVM22, "The SPI chip select". `spi_transfer` refuses a chip-select pin
  that is one of the bus's own lines (D11 COPI, D12 CIPO, D13 SCK) with
  `ResourceBusy` before the backend is asked: driving it as a GPIO would
  fight the controller, and the bus's close would release it twice. D10, the
  conventional chip select, and every other header output pin still pass.
