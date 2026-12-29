## Unreleased: the TCP fault test no longer measures machine load (#24269)

- Only the step where the server says nothing has a short deadline. The other
  faults are decided by what the server sends, so their deadline is a hang
  guard: the recovery exchange waits on the server thread, which alone could
  exceed 200 ms on a loaded machine.
- Each fault now asserts its own message. The oversized-reply case had been
  passing on a timeout without reaching the 64 KiB limit.
