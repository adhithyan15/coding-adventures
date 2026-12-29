## Unreleased — D0 and D1 have no mode on the serial-link boards

- BVM22, "Transport pins have no mode". New `ARDUINO_SERIAL_LINK_DIGITAL_PINS`
  (the standard header with D0 and D1 reserved) for the Uno R3, classic Nano
  and Pro Mini, and `ARDUINO_MEGA_2560_DIGITAL_PINS` reserves D0 and D1 too,
  both through the const fn `serial_link_on_d0_d1`. `gpio_open` refuses
  them; boards with native USB keep D0 and D1 as ordinary pins.
- The fault-stop hook undrives every pin with a mode; the
  `serial_transport_on_d0_d1` filter is gone from it (the function stays,
  and the tests check its boards' D0 and D1 have no mode).
- `gpio_close` of a pin with no mode is `Ok` and touches nothing.
- Tests: D0/D1 refused in every mode exactly on the serial-link boards;
  every release of something never opened is `Ok`; P12's close oracle knows
  modeless pins.
