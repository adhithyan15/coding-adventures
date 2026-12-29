### Fixed

- Bus recovery stopped clocking as soon as SDA read high and tried one STOP, so
  a target cut off while sending could be reported stuck (`BoardFault`). It now
  makes all nine clocks and retries the STOP once. The fake models a target
  that shifts a byte.
