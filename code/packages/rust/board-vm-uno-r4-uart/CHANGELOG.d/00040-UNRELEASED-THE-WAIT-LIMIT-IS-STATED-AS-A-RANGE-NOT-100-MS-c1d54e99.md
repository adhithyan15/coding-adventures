## Unreleased — the wait limit is stated as a range, not 100 ms

- The module notes, the `UNO_R4_UART_WAIT_LIMIT_US` doc and the README's
  "Every wait has a limit" table no longer say a wait lasts at most 100 ms.
  4 800 000 polls of at least one cycle are nominally *at least* 100 ms.
  The release build's read loop is 12 instructions a poll, roughly 20 to 30
  cycles on the RA4M1, so a read gives up after at most about 3 s; the
  write and flush loops (about 4 instructions a poll) after at most about
  1 s. These are estimates from the disassembly; the real ceiling is a
  hardware measurement (BVM27's W13).
- The notes also record that `Wire`'s own I2C timeout counts calls of this
  firmware's `micros()`, a call counter, so it is 100 000 loop laps (about
  40 ms), not 100 ms of time.
- Documentation only; no code changes.
