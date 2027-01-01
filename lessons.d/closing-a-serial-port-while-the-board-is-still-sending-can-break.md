---
category: Compiler / VM / language pipeline
---

# Closing a serial port while the board is still sending can break the host driver for the next open, so close only a quiet line and prove a fresh port is in step before using it

Back-to-back `board-vm-session` sessions on an ESP32 DevKit V1 (CP210x USB
bridge, macOS, 921600 baud) failed at HELLO with `Transport(Io)` and then,
for every later session, `Protocol(InputTooShort)`. The same sessions passed
10 of 10 on a Raspberry Pi Pico (USB CDC, a different driver).

A raw probe on the wire showed the board was not at fault:

- Closing the port while bytes are still arriving leaves the macOS CP210x
  driver broken for the next open. Reads then return old input, zeros and
  copies of the last bytes received, at 360 to 640 KB/s on a line that
  carries 92 KB/s, for as long as anyone reads (2.8 MB in 8 s). `FIONREAD`
  says 0, `tcflush` clears nothing, and closing and reopening does not help.
- It stops when new bytes really arrive from the board, sometimes only at the
  second arrival. The arrival that ends it can have replayed bytes stuck to
  its front, with no `00` between them.
- Closing with unread input is harmless if the line is quiet. Only a close
  during reception triggers it. DTR and RTS make no difference: it happens
  with both asserted and with both released, and the board does not reset.

The session triggered it twice over. After `quit` it closed at once, while
the board was still sending the trace of the last run. The next session read
a replayed `00` as the answer to HELLO, failed within a millisecond, and
closed while the real answer was arriving, which broke the one after.

The session now closes a port only after 50 ms of silence, and starts by
sending HELLO with a fresh nonce until that HELLO is answered and the line is
quiet (BVM04h section 2.2).

What to do:

- Before closing a serial port, read until the line has been quiet for a few
  tens of milliseconds. Do it on the failure paths too: an early error exit
  is exactly when an answer is still on its way.
- Do not trust the first bytes from a fresh port, and do not rely on
  `tcflush` or a settle delay to make them trustworthy. Ask a question only
  this session could have asked (a nonce) and discard until it is answered.
- A fixed handshake nonce cannot tell an old answer from a new one. The
  session's HELLO used one constant for every run.
- When input arrives faster than the baud rate allows, it did not come from
  the board. Count bytes against the line rate and say so in the error.
- Put a raw byte probe on the wire before reasoning about a protocol error.
  `InputTooShort` was a driver replaying zeros, not a short frame.
- Kill a session mid-exchange as a test on real hardware. Nothing in the
  session can close quietly when it is killed, so only start-up can recover.
