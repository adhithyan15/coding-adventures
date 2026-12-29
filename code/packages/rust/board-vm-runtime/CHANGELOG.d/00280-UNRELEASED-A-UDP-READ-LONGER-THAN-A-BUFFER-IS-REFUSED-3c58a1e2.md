## Unreleased — a UDP read longer than a byte buffer is refused

- Security fix (behaviour change): `network.udp.read_bytes` with a length
  above 32 now faults with `ByteBufferTooLarge`, with only the length popped
  and before the HAL is called, as `i2c.read`, `i2c.transfer`,
  `spi.transfer` and `storage.read` already did. It used to pass the length
  to the HAL.
