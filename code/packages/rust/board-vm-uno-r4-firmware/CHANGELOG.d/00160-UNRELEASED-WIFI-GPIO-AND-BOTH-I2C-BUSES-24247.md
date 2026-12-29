## Unreleased: GPIO on D0 to D19, and I2C that can work (#24247)

- GPIO was an output on D13 only. Every header pin is now input, output or
  input with pull-up, and reads sample the pin.
- Fixed: the bridge answered no pin function for SCL or SDA, so `TwoWire`
  could not configure either bus and every I2C call failed.
- The Qwiic bus (bus 1) opens: the bridge's pin table reaches D27.
- Status blinks leave D13 alone while a program has it open.
- Not yet checked on a board; BVM26 lists the check.
