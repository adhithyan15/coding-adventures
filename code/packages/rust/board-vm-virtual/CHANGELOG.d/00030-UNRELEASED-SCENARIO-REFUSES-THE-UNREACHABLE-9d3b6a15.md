### Changed

- A scenario that wires what no program could reach is refused with its line:
  an I²C bus or a pin the profile's own HAL will not open. So is an I²C
  address outside 0x08 to 0x77.
- A fault that cannot be acted out names the fault's own line, not the line of
  its part or pin.
- `A0` to `A5` are read from the Uno R4 port's pin table.
