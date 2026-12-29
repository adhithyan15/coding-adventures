## Unreleased — bus_lines for a HAL with no buses

- Implements the new required `BoardHal::bus_lines` with `BusLines::NONE`:
  this HAL opens no bus, so no bus holds a pin.
