## Unreleased — a waiting capability call is a budget check point

- **Behaviour change.** A slice now also checks its budget when a capability
  call that may have waited returns successfully, in addition to slice entry
  and taken backward jumps. A security review found that a budget checked
  only where a loop closes bounds instructions and not time: a program with
  no backward jump was one slice, and `PUSH_U16 65535` followed by repeated
  `DUP; CALL time.sleep_ms` sleeps 65.5 seconds every three bytes (about 49
  hours in an 8 KB program), during which a device that runs background
  work between polls answers nothing.
- Five capabilities return at once and are not check points: `gpio.open`,
  `gpio.write`, `gpio.read`, `gpio.close` and `time.now_ms`. Every other
  capability id is a check point, including ids no board defines yet, so a
  capability added later is bounded until it is shown never to wait.
- The bound on instructions is unchanged (`b - 1 + L`; the new check point
  only ever stops a slice sooner). New bound on time: a slice makes at most
  one waiting call after its budget is reached, so a budget-1 slice makes at
  most one. A single call is not shortened: one `time.sleep_ms` can still
  take 65.535 seconds.
- Where programs stop moves. Blink (3 instructions of setup, an
  11-instruction lap with two sleeps) on a budget of 1 used to run a lap per
  slice (14, then 11 each); it now stops at each sleep and at the lap's end
  (8, then 5, 1, 5, 5, 1, ...). A loop that only uses pins and the clock
  still runs one lap per slice.
- The dispatch loop gains one test after each `CALL` (the capability id
  against the five, and the budget only for the others). It is on the call
  path, not on every instruction, but the loop's machine code is different,
  so the board measurements recorded in BVM03 for commit `374cc358ce`
  describe the previous loop and have to be repeated before they are quoted
  for this one.
- Tests: the reference interpreter in `tests/budget_horizon.rs` now runs
  capability calls and has its own table of the five, written from BVM03 by
  number; the random programs sleep and read the clock; the layout oracles
  predict both kinds of stop on the first and on every resumed slice. New
  unit tests: a straight line of forty 65.5-second sleeps yields after each
  one, a sleep that ends the program halts, a failed sleep is its error;
  the table agrees with BVM03 for all 65,536 ids; a pin loop is only
  stopped where it closes. Negative control: with the new check removed,
  seven tests fail and the bound and termination tests pass.
- `add_executed_to` is documented as deliberately left in flash on a
  `hot-path-in-ram` build: it runs once per slice.
- Coverage (`cargo llvm-cov` 0.9.0): 4,161 of 4,185 lines of `src/lib.rs`
  are run by at least one test (99.43%; 99.50% under `meter-in-memory`).
