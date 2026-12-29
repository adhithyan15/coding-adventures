## Unreleased — a descriptor for what the HAL runs

- `uno_r4_device_descriptor_for_capabilities` is public. A HAL that
  implements less than the Uno R4 WiFi table (the BVM20 bench's) can now
  advertise what it runs. The whole table (56 entries) makes a 1,206-byte
  CAPS_REPORT, which no 256-byte frame can carry, so a device built on
  `uno_r4_device_descriptor` cannot answer CAPS_QUERY. `UnoR4Board::into_device`
  already used the HAL's resolved capabilities and is unchanged.
- Tests drive CAPS_QUERY end to end through a fake-backed device: the blink
  descriptor answers with its 8 entries; the whole table answers BoardFault.
- Known gap: with the blink set the constructor still adds
  `led_matrix.frame` for any target with a matrix. Admission refuses a call
  to it on a HAL without one, but it is advertised.
