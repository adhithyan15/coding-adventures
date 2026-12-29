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

### Fixed before release (security review)

- **A write could block for ever.** `serialport` leaves a Unix descriptor
  blocking, so the write timeout covered only the wait for room, not the
  `write(2)`. A board that stopped reading held a dirty I/O thread and the
  board process. The NIF now keeps the descriptor non-blocking, and the
  transport offers unsent bytes again until `write_timeout_ms`.
- A port used by two processes at once answers `{:error, :busy}` to read,
  write and clear instead of parking a dirty thread on its lock.

### Fixed before release (hardware diagnosis, ESP32 with a CP210x on macOS)

- **A dirty line broke the next session** (`hello_nonce_mismatch`). Opening
  now synchronises: `00` and a HELLO with a fresh nonce, everything else
  discarded, retried, then quiet (`Transport.Serial.Sync`). Closing waits for
  quiet on every path (`Transport.Serial.Line`), and the NIF does the same for
  a port dropped without close.
- The console filter counts lone `00` chunks under its 16-chunk bound.
- New options `sync_timeout_ms`, `clock` and `nonce`.

### Tests

- A scripted port with a virtual board injects open, clear, write, short
  write, timeout, garbage, disconnect, close and console faults, each
  followed by a working new Board. The native port code runs on a
  pseudo-terminal made by `python3` (Unix only).
