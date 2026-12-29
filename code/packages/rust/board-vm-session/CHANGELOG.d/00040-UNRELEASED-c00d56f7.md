## Unreleased

### Security

- The console filter bounded one exchange in bytes (65,536 a chunk) and chunks
  (16 dropped in a row) but not in time, and the port's read timeout is per
  byte. A board sending one byte just inside every timeout held a request for
  about 18 hours a chunk at the default timeout; a board flooding console
  text at 115200 baud held one for about 90 s whatever `--timeout-ms` said.
  `ConsoleFilter::with_exchange_limit` takes an injected clock and a limit:
  the deadline starts when a request is written and is checked before every
  byte read; past it the read fails with `TimedOut`, which the session
  already handles by dropping the connection. `open_in_step` sets the limit
  to `Timing::exchange_limit_us`: `--timeout-ms` plus the time the line
  carries one 65,536-byte chunk (BVM04h section 2.2).

### Fixed

- An `err` message was cut at 160 characters, which removed the hint from a
  start that could not get in step. Whole messages are now cut at 480; text
  quoted from the client or the board is still cut at 160. The serial path
  moved to the end of the start-up message.
