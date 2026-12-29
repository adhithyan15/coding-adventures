## Unreleased — the Pico W and the serial-link Arduinos get their own pin tables

- BVM22 migration step 1, "Transport pins have no mode". The Uno R3,
  classic Nano and Pro Mini host tables map `ARDUINO_SERIAL_LINK_DIGITAL_PINS`
  (D0 and D1 reserved: the USB bridge), and the Pico W maps the new
  `PICO_W_DIGITAL_PINS` (GPIO23 to GPIO25 reserved: the wireless chip). The
  ESP32 and Mega 2560 tables pick up their reserved transport pins from the
  descriptor crates' constants unchanged.
- This crate had no changelog; this is its first entry.
