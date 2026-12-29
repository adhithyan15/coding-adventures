---
category: Security boundaries
---

# A blocking read on a board must have a limit, or a silent line locks the board with its outputs driven

### What went wrong

The Uno R4's UART read for a program (`uart.read`) spun on the SCI status
register until a byte arrived. With nothing on the line it never returned.
The board then never read another host frame, so `STOP` and `RESET_VM`,
the two ways the host releases what a program holds, were never served,
and every output the program drove stayed driven until a power cycle. The
release work around it (release on every run path, the fault-stop hook,
`RESET_VM` that always resets) assumed every HAL call comes back. BVM03
already said a port must state its `T`, the longest one HAL call may block,
but nobody had checked that the Uno R4 had one.

It was invisible to every test: the wait loop sat inside an
`#[cfg(target_arch = "arm")]` module that read registers through raw
pointers, so no host test could reach it.

### The fix

The wait logic is generic over a four-method `SciRegisters` trait, with
the board's volatile registers as one implementation and a test fake as
another. Every wait a program can cause takes a limit derived from the
port: the Arduino core's I2C timeout figure (100 ms) as status polls at
48 MHz, counting a poll as at least one cycle so the wait is never shorter
than 100 ms. A limit counted in polls is finite but not a time: a real poll
is 20 to 30 cycles, so the read gives up after at most about 3 s. State
such a limit as a range and measure the ceiling on the board. Past it the read answers a typed `Timeout`, the run faults and
releases, and the board serves its host again. Tests use a fake SCI that
never becomes ready. The test of zero polls found an underflow in the
first version of the bounded loop.

### What to do differently

- For every HAL call, ask "what if the other side never answers?" and
  write down the limit. A wait with no limit is a lock, whatever the
  release logic around it does.
- The only wait that may be unbounded is a transport waiting for its host:
  that is the board idling, and the bytes it waits for include `STOP`.
- Keep hardware access behind a narrow trait even in `no_std` code, so the
  logic around it (waits, error order) runs on the host against a fake.
