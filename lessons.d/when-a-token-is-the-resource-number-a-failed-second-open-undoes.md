---
category: Testing & coverage
---

# When a token is the resource number, a failed second open undoes the first open's resource

### What went wrong

BVM22 says a failing open leaves nothing attached, so every Board VM port
undoes a failed open itself: it releases the pin, or closes the bus, it was
asked for. On the ports a handle's token is that same pin or bus number.
So when a program opened GPIO 2, kept the handle, and opened GPIO 2 again,
and the second open failed, the port's undoing released pin 2: the first
handle's pin, which the program still held. If the second open succeeded
instead, two handles named one pin, and closing either undrove both.

Two more gaps sat next to it. Each port dropped the undoing's own result
with `let _ =`, so an undoing that failed left a pin driven that no token
recorded, and the run reported only the open's error. And `spi.transfer`
takes a chip-select pin with no handle, which the bus's close undrives,
so a chip select that a GPIO handle held was undriven under that handle.

The release tests passed throughout. Their fake HAL handed out fresh
tokens and kept no per-pin ownership, so a duplicate open looked like two
independent resources.

### The fix

The runtime records the pin or bus number of every handle and refuses a
second open of the same kind on the same number with `ResourceBusy` before
the HAL is called. It refuses a chip select that a GPIO handle holds the
same way, and the Uno R4 board refuses a chip select on the bus's own
lines. A port whose undoing fails runs its fault-stop hook and answers
`BoardFault`. The fakes that count calls now answer a distinct error for a
plain failed open (`ResourceBusy`), so the passthrough and the `BoardFault`
can be told apart.

### What to do differently

When a token is derived from the resource rather than issued fresh, an
undo keyed by that token acts on every holder of the resource. Decide who
owns the resource before the HAL is called, and make the test fake key
its state by the resource too, not by a counter. Never discard the result
of a cleanup with `let _ =` on a path whose contract is "nothing left
behind". When a fake's failing call answers the same error the code under
test converts failures into, a dropped conversion goes unseen.
