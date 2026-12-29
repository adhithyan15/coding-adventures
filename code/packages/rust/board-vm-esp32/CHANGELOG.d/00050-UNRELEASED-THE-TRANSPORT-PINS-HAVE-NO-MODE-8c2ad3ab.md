## Unreleased — the transport pins have no mode

- BVM22, "Transport pins have no mode". GPIO1 and GPIO3 (UART0, the host
  link and flashing console) now have no mode in
  `ESP32_DEVKIT_V1_DIGITAL_PINS`, so `gpio_open` refuses them in every mode
  with `UnsupportedMode` and the backend never hears of it. A compile-time
  assertion checks every pin in `ESP32_DEVKIT_V1_TRANSPORT_PINS` has no mode.
- The fault-stop hook undrives every pin with a mode; the separate
  transport filter is gone, since the table already excludes them.
- `gpio_close` of a pin with no mode (a flash or transport pin) is `Ok` and
  touches nothing: it was never opened, and touching it would disturb the
  flash or the host link.
- Tests: transport pins refused in every mode; every release of something
  never opened is `Ok` (the `BoardHal` release contract); P12's close oracle
  knows modeless pins.
