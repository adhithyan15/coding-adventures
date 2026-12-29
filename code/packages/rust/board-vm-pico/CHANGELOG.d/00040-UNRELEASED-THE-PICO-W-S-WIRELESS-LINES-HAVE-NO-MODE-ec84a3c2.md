## Unreleased — the Pico W's wireless lines have no mode

- BVM22, "Transport pins have no mode". New `PICO_W_DIGITAL_PINS`: the
  Pico's table with GPIO23 to GPIO25 (the wireless chip's power, data and
  chip select) given no mode. `PICO_W` uses it, and the HAL reads its own
  variant's table (`PicoBoard::pins`) for every pin check, so a Pico W
  program cannot open those lines. On a Pico, GPIO25 is the LED and keeps
  its modes.
- The fault-stop hook undrives every pin with a mode in the board's table;
  the separate wireless filter is gone.
- `gpio_close` of a pin with no mode is `Ok` and touches nothing (touching
  would disturb the radio). New `DigitalPinDescriptor::has_mode`.
- Tests: P12 runs each board against its own table; the two tables differ
  in exactly the three wireless lines; every release of something never
  opened is `Ok`.
