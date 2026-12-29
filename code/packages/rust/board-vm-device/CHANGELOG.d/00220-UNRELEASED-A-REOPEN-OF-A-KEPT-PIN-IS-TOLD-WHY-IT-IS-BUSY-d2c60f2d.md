## Unreleased — a reopen of a kept pin is told why it is busy

- A run refused with `ResourceBusy` after it started with handles or
  outputs an earlier run kept is now answered with
  `KEPT_BUSY_MESSAGE`, "resource busy while kept handles or outputs are
  held: STOP, RESET_VM or close them", in place of "runtime rejected
  program". The code (`ERROR_INVALID_PROGRAM`) and the bytecode offset
  are unchanged. This is the "open, write, keep" run twice case: the
  second run's open finds the kept handle (BVM22, "One owner per pin").
- What was kept is read after the optional `RESET_VM_BEFORE_RUN` and
  the discard of a paused background run, so a RUN that resets first is
  never refused, and applies to a background RUN's first slice as well.
- A `ResourceBusy` with nothing kept now says "resource busy".
- The runtime's `ResourceBusy` does not name the owner it collided with,
  so the words say only what is certain (kept handles or outputs are
  held) and the way out.
- Tests: `a_reopen_of_a_kept_pin_is_told_why_it_is_busy` (foreground and
  background, then a third run and a reset-first run succeed) and
  `a_run_that_takes_its_own_pin_twice_is_plain_resource_busy`.
