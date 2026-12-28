## Unreleased — serial transport

### Added

- **`Transport.Serial`**: drive a board over USB serial,
  `{Transport.Serial, path:, baud:, console_prefix:}`. It opens 8N1 with DTR
  asserted, clears the input, waits `settle_ms` (default 2,000) and clears
  again before the first write. Bad options are typed errors and open nothing.
- **`Transport.Serial.Port`**, the injected behaviour for port operations,
  and `NativePort`, its default.
- **`Transport.Serial.ConsoleFilter`**: discards firmware console chunks that
  contain `console_prefix`, with a 65,536-byte chunk limit and at most 16
  console chunks between frames.
- **NIF functions** `serial_open`, `serial_clear_input`, `serial_write`,
  `serial_read` and `serial_close` over `board-vm-serial`, on dirty I/O
  schedulers. A port resource dropped without close releases the port. The
  NIF now has 18 functions.

### Tests

- A scripted port with a virtual board injects open, clear, write, short
  write, timeout, garbage, disconnect, close and console faults, each
  followed by a working new Board. The native port code runs on a
  pseudo-terminal made by `python3` (Unix only).
