# board-vm-uno-r4-uart

Uno R4 WiFi UART backend for Board VM firmware transports.

The Arduino Uno R4 WiFi core builds sketches with `NO_USB`, so Arduino
`Serial` maps to `_UART1_`, not native USB CDC. In the Uno R4 WiFi variant,
`_UART1_` uses D22/D23, which are RA4M1 P109/P110 on SCI9. This crate keeps
that board-specific setup outside the generic Board VM runtime and exposes it
as a `board-vm-uart` `BlockingUart`.

The first implementation supports the host/default `115200 8N1` profile.

## Every wait has a limit

A program's `uart.read` must come back: a read that spins until a byte
arrives keeps the board from ever serving `STOP` or `RESET_VM`, with its
outputs still driven. So every wait a program can cause gives up after
4 800 000 status polls (`UNO_R4_UART_WAIT_POLLS`) and ends in
`UnoR4UartError::Timeout`. A poll is at least one cycle at 48 MHz, so the
wait is nominally at least 100 ms (the figure the Arduino core's `Wire`
library uses for its I2C timeout). A real poll is longer, and the estimates
below come from the release build's disassembly; the real figures are a
hardware measurement (BVM27's W13).

| call                                   | gives up after (estimated)       |
|----------------------------------------|----------------------------------|
| `read_byte_within_limit()` (a program) | at least 100 ms, at most about 3 s (12 instructions, about 20 to 30 cycles a poll) |
| `write_byte()`, `flush()`              | at least 100 ms, at most about 1 s (about 4 instructions a poll) |
| `BlockingUart::read_byte()` (the host transport) | never: the board is idle, waiting for its host |

A wait with no limit calls the `idle` hook given to `new` before every look
at the status (`receive` with `Wait::Forever`). The firmware passes a read of
its clock, which would otherwise miss counter wraps while the line is silent.
Bounded waits never call it.

The wait logic (`receive`, `transmit`, `drain`) is generic over
`SciRegisters`, so it is tested on the host with a fake SCI that never
becomes ready:

```rust
use board_vm_uno_r4_uart::{receive, SciRegisters, UnoR4UartError, Wait};

struct Silent;
impl SciRegisters for Silent {
    fn status(&mut self) -> u8 { 0 }
    fn clear_errors(&mut self, _status: u8) {}
    fn read_data(&mut self) -> u8 { 0 }
    fn write_data(&mut self, _byte: u8) {}
}

assert_eq!(
    receive(&mut Silent, Wait::Polls(10), &mut || ()),
    Err(UnoR4UartError::Timeout)
);
```
