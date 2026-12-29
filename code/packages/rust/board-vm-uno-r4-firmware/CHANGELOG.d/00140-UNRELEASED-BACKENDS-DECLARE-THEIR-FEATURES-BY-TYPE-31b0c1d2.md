## Unreleased — the backends declare their features by type (BVM22a step 3.1b)

- `UnoR4WifiLedBackend` and `UnoR4WifiPwmBackend` implement one
  `board-vm-uno-r4` trait per feature they have.
- A compile-time assertion checks what each advertises on the WiFi board,
  field by field. The `CAPS_REPORT` bytes are unchanged.
- `ByteBuffer` is imported only where the Arduino USB link build uses it,
  which removes an unused-import warning from the other builds.
