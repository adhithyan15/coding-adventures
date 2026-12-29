## Unreleased: timed slices (BVM27 W5)

- `SliceLimits`, `run_module_timed_slice` and `run_code_timed_slice`: a slice
  ends on an instruction limit, a wall limit after a call that may wait, or
  inside a sleep longer than the poll interval, which is then owed and paid in
  quanta.
- `RuntimeErrorKind::ClockStuck` and a wrapping instruction counter: a run
  whose clock has stopped faults.
- `DISPATCH_FORM`, with a test that hashes the dispatch loop's source.
- The untimed entry points behave as before. No port passes limits yet.
