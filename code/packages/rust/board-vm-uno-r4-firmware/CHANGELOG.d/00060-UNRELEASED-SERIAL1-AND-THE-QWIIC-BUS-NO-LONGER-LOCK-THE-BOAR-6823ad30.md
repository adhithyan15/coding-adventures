## Unreleased — Serial1 and the Qwiic bus no longer lock the board

- Closing UART bus 0 (Serial1, D22 and D23) and I2C bus 1 (Qwiic, D26 and
  D27) on the WiFi PWM backend always failed: the C++ bridge's
  `release_pin` refuses any pin beyond its pin table, which holds only D0
  to D19. A failed release is fail-closed, so the board refused every run
  until a power cycle. Serial1 is now released by register writes
  (`board_vm_uno_r4_uart::release_serial_pins`). Opening the Qwiic bus is
  refused with `UnsupportedMode`, since the core's `TwoWire` cannot
  configure a pin outside the table; closing it has nothing to undo. The
  bridge's Wire1 slot and its `board_vm_uno_r4_pin_release` are removed.
- New `uno_r4_wifi_release`: the release and open policy, written against
  the narrow `UnoR4WifiReleasePort` trait. The backend implements the
  trait with the real bridge. Tests drive a model of the bridge that
  answers false beyond the table, as the C++ does, and check that every
  release the board can ask for succeeds and stays inside the table. Other
  tests read the C++ source to keep its tables equal to the model's.
- The C++ `static_assert`s that its table is D0 to D19 and that every PWM,
  ADC, DAC, header SPI and header I2C pin is inside it.
- The DAC is recorded as opened as soon as `R_DAC_Open` succeeds, and as
  started only once `R_DAC_Start` succeeds. A write that fails between the
  two now leaves the release a DAC to stop and close, and a later write
  retries the start instead of opening it twice.
- Built against the Arduino Renesas core 1.5.3 with the 14.3 Arm GCC: the
  bridge compiles and every firmware binary links, the TinyUSB SerialUSB
  server included.
