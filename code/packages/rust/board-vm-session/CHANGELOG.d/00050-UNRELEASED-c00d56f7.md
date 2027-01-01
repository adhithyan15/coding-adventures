## Unreleased

### Security

- The exchange deadline of the previous entry applied only with
  `--console-prefix`. Without it the session used `board-vm-cli`'s frame
  transport, whose only bounds are a 1024-byte frame and a per-byte timeout:
  a board sending one byte just inside every timeout held one request for
  1024 timeouts (17 minutes at the default, 7 days at `--timeout-ms 600000`).
  Every serial port and TCP connection now gets the same deadline
  (`Timing::exchange_limit_us`, injected clock). `sync::bounded_frames` is
  the deadline alone, for sockets.

### Changed

- Serial ports without `--console-prefix` are also brought into step at
  start and closed only when quiet (BVM04h section 2.2), through the same
  `open_in_step` with an empty prefix. Such a start now sends `00` and one
  extra HELLO (request ids from `0xB000`), and a close takes at least 50 ms.
  The port is still opened by `board-vm-cli` with the board's open plan.
- Bluetooth endpoints are unchanged and not covered by the deadline.
