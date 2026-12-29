---
category: Testing & coverage
---

# A release that can never succeed locks a fail-closed board until a power cycle

### What went wrong

BVM22 makes a failed release fail closed: the resource stays recorded and
every later run is refused with `CleanupPending` until a release succeeds.
On the Uno R4 WiFi, two releases could never succeed. `close_uart(0)` asked
the C++ bridge to undrive D22 and D23, and `close_i2c(1)` asked it to undrive
D26 and D27. The bridge's `release_pin` answers false for any pin beyond its
own Arduino pin table, and that table holds only the header, D0 to D19. So a
program that opened Serial1 or the Qwiic bus put the board into a state that
no retry, `STOP` or `RESET_VM` could clear. The Qwiic bus had never worked
either: the core's `TwoWire::cfg_pins` refuses a pin at or beyond the same
table length, so `Wire1.begin()` configured nothing.

Every test passed. The tests faked the whole backend at the Rust trait, and
the code that would have failed was C++ that the step-1 machine did not
compile. A fake that answers `Ok` to every release cannot show that a
release is impossible.

### The fix

Serial1 is released by the same register writes that configured it, and
opening the Qwiic bus is refused. The release policy moved into a small
module written against a narrow trait over the bridge, and its tests drive
a model of the bridge that answers false for a pin beyond the table, as the
C++ does. The C++ `static_assert`s that every pin it configures or releases
is in its table, and a test reads the C++ source to keep the model's tables
equal to the real ones.

### What to do differently

When a failure is fail-closed, check that the release path can succeed for
every resource the open path accepts, against a fake that models the real
limits, not one that agrees with everything. Compile the foreign-language
half of a port before relying on it: the C++ was buildable here all along,
from the bench's Arduino data directory and the 14.3 Arm GCC.
