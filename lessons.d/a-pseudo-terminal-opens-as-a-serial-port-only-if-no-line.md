---
category: Testing & coverage
---

# A pseudo-terminal opens as a serial port only if no line rate is set

### What went wrong

Ruby and Python tests put a fake board on the master side of a pseudo-terminal
and open the slave side with the real Rust serial transport. On macOS the open
failed with "Not a typewriter": `serialport` sets the line rate with an
Apple-specific ioctl that pseudo-terminals do not support. An older Ruby test
had passed only because its transport was `stty` plus `File.open`.

A second trap in the same harness: `serialport::TTYPort::pair()` keeps an
exclusive lock on the slave, so opening its path again fails until that handle
is dropped.

### What to do

Open a pseudo-terminal with baud rate 0 (and leave DTR alone). `serialport`
then skips both. Make it an explicit option that is off by default
(`SerialOptions::pseudo_terminal`); do not guess it from the path.
