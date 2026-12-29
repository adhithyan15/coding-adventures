## Unreleased — every wait a program causes has a limit

- Security round 2, item 2 (LOW). A read with nothing arriving spun for
  ever, so the board never served `STOP` or `RESET_VM` and its outputs
  stayed driven. The wait logic is now generic over a small
  `SciRegisters` trait (the board's volatile `Sci9`, or a test fake), and
  `receive`, `transmit` and `drain` take a limit.
- The limit is the Uno R4 port's `T`, the Arduino core's I2C timeout
  (`UNO_R4_UART_WAIT_LIMIT_US`, 100 ms), as status polls at 48 MHz
  (`UNO_R4_UART_WAIT_POLLS`, 4 800 000; a poll takes at least one cycle,
  so the wait is never shorter than the limit). Past it: the new
  `UnoR4UartError::Timeout`.
- `read_byte_within_limit()` is the program's read. The transport's
  `BlockingUart::read_byte` still waits for ever (a board waiting for its
  host is idle, and `STOP` is among the bytes it waits for); its writes and
  flush are bounded.
- The pre-existing `needless_return` clippy failure on the arm build is gone
  with the old `read_byte`.
- Tests with a fake SCI that never becomes ready: the read, write and flush
  time out after exactly their polls (at the real limit too), readiness on
  the last poll still counts, zero polls still looks once, the transport
  waits past the limit, and line errors are reported and cleared in order.
