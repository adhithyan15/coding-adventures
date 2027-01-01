---
category: Rust
---

# A serial port write timeout that only polls for readiness does not bound the write

`serialport` 4.10.1 on Unix opens the tty non-blocking, clears the flag, and
implements `write` as `poll(POLLOUT, timeout)` followed by one blocking
`write(2)`. `POLLOUT` only says some room is free, so a buffer larger than that
room sleeps until a stalled reader takes it all. `flush` is `tcdrain`, equally
unbounded. `board-vm-serial` advertised read/write timeouts and a board that
stopped reading could block it forever.

The fix is to set `O_NONBLOCK` again, loop against one deadline per operation
(override `write_all`, or each partial write gets a fresh timeout), and watch
`bytes_to_write()` instead of calling `tcdrain`.

For any library "timeout": check which system call it actually covers, and test
it against a peer that never reads (a pty master is enough), under a watchdog
and with a write much larger than the kernel buffer. A small write fits in the
buffer and passes whether or not the bug is there.
