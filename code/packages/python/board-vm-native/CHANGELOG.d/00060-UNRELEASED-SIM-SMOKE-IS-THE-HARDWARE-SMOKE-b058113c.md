## Unreleased: sim smoke is the hardware smoke

### Fixed

- `connect(..., smoke=True)` on `sim://` runs the same smoke test as on
  hardware, `CAPS_QUERY` included, instead of skipping it on the Uno R4 WiFi
  profile.
