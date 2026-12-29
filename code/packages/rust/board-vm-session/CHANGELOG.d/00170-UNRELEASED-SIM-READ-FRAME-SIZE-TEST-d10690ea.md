## Unreleased: sim read frame size test

### Changed

- Tests: the `sim://` BME280 read is pinned to the frame size in the board's
  `HELLO_ACK`, with a board that reports a smaller one.
