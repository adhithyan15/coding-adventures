---
category: Testing & coverage
---

# macOS refuses to set a line speed on a pseudo-terminal, so a pty stand-in for a serial port must be opened at baud 0

`serialport` sets the speed on macOS with the `IOSSIOSPEED` ioctl, which a
pseudo-terminal does not implement, so opening one with a real baud rate
fails there (Linux accepts it). `serialport` skips the ioctl when the rate is
0. Keep the public option validation strict (no 0) and let the pty test pass
0 through the injected port backend, or the lower-level open call.
