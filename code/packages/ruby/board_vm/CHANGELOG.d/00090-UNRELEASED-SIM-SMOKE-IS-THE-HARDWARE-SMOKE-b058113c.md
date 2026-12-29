## Unreleased: sim smoke is the hardware smoke

### Fixed

- `connect(..., smoke: true)` on `sim://` runs the same smoke test as on
  hardware, `CAPS_QUERY` included. On the Uno R4 WiFi profile it now raises,
  as that board does (issue #24245).
