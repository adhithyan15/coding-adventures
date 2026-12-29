## Unreleased — a budget stop can be at a sleep's return

- Test expectation only; the loopback board's own code is unchanged. The
  runtime now also checks its budget when a capability call that may have
  waited returns (BVM03, "Instruction Budget"), so blink run with a budget
  of 3 stops when its first sleep returns: 8 instructions, 250 ms and 4
  board events (open, write, sleep, and the reset's close), where it used
  to finish the lap at 14 instructions, 500 ms and 6 events.
