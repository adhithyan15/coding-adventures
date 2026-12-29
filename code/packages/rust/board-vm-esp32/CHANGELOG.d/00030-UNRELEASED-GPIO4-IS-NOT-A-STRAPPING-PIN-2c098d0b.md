## Unreleased — GPIO4 is not a strapping pin

- `ESP32_DEVKIT_V1_DIGITAL_PINS` marked GPIO4 `boot_strap`. The ESP32's
  strapping pins are GPIO0, GPIO2, GPIO5, GPIO12 (MTDI) and GPIO15 (MTDO)
  (ESP32 Series Datasheet, "Strapping Pins"); GPIO5, 12 and 15 were already
  marked. GPIO4's flag is now false, and `board-vm-targets` picks the fix up
  through its mapping of this table.
- Test: `boot_strap_flags_are_exactly_the_five_strapping_pins`. Negative
  control run: setting GPIO4's flag again fails it.
