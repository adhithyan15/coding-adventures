## Unreleased — the LED firmware's `CAPS_REPORT` bytes are pinned

- A host test builds `UnoR4Board<Wifi, UnoR4WifiLedBackend>` and the
  Minima's, and compares each `CAPS_REPORT` response with a fixture captured
  before the backends' features became types.
- The LED backend and LED modules are compiled for tests as well as ARM, with
  the HAL crates as host dev-dependencies. The PWM backend stays ARM only.
