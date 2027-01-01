## Unreleased — Build-time construction

- `BoardVmDevice::new` and `DeviceStreamEndpoint::new` are now `const fn`. Building the device at boot made the whole device, its program buffer included, a stack temporary: on the ESP32 that overflowed the Arduino loop task's 8 KB stack and the board crash-looped at start, and the Uno R4 WiFi's main stack is 1 KB, where it would overwrite memory silently. Firmware can now declare the device as a `static` the image lays out.
- New `set_board_nonce` sets the per-boot nonce of a device built that way. It changes the nonce and nothing else, so it cannot widen what the board advertises or admits.
- `tests/const_construction.rs` keeps the constructors usable in a `const` (a regression fails to compile) and checks that `set_board_nonce` changes only the nonce HELLO reports.
