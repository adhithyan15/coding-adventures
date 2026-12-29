---
category: Compiler / VM / language pipeline
---

# A Board VM client tested only against sim:// misses what real firmware does: one-slice background runs, console text on the wire, and a clock that does not start at zero

The Lua client for `board-vm-session` passed 34 tests at 99% line coverage,
all against `sim://` and a fake process. Its first run on a real board (the
BVM20 bench's live firmware on a Raspberry Pi Pico) found three things the
simulator hides:

- **Background runs stop after one slice.** Without `foreground`, `run`
  sets the BACKGROUND_RUN flag. The simulator runs the whole budget at once;
  a real board runs one slice, answers `running`, and goes on only if its
  firmware polls. The bench firmware does not, so a 92-instruction blink
  stopped at 13. The Lua client had no way to ask for a foreground run.
- **Firmware text on the protocol wire.** The bench firmware prints its trace
  after the RUN report. Without `--console-prefix` that text was still in the
  port when the next session opened, and alternate sessions failed with
  `Transport(Io)` (5 of 10). The AWK client already passed the option; the
  Lua client could not.
- **`elapsed_ms` is the board's clock, not the run's duration.** The device
  fills it with `now_ms()` at the end of the run. The simulator's clock
  starts at zero for each run, so the two agree there and the README example
  (`halted 1500`) looked right. On the Pico it read 218,158 ms for a
  one-second program, and grew by the wall-clock time between sessions.

The Lua client now has `foreground` and `console_prefix`. The device's
`elapsed_ms` is its own fix.

What to do:

- Run every new client against at least one real board before calling it
  done, with the bench's live firmware, which prints on the wire and does not
  poll background runs.
- When a session option is added for one client, add it to every client in
  the same change, or open an issue naming the ones left.
- A fake that makes a field come out right by accident (a clock starting at
  zero) is not evidence for that field. Give the fake a non-zero clock.

