## Unreleased: connect opens its serial port

### Changed

- `connect` over serial uses `port=` without a `transport=`: the first session
  builds a `SerialTransport` for it, as the Ruby SDK does and as TCP and
  Bluetooth already did. `serial_transport=` replaces the constructor.
