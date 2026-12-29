## Unreleased — a new run starts only at its validated entry depth

- BVM22 migration step 1, "Run entry state". Every run function now
  refuses to start a new run (a cursor that has executed nothing) unless the
  operand stack is at the module's entry depth: 0, or 1 for a module flagged
  `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES`; `run_code` and
  `run_code_slice` have entry depth 0. The refusal is the new
  `RuntimeErrorKind::EntryDepthMismatch` at ip 0, before the interpreter, and
  changes nothing: the runtime does not clear the stack itself. A resumed
  cursor is not checked. Before this, a run after one that left values began
  deeper than `validate` assumed, and a flagged module on an empty stack
  began shallower; the interpreter's own checks still stopped the overflow
  or underflow, but only after earlier instructions had run.
- New `Runtime::stack_depth()`.
- The interpreter's dispatch loop is unchanged: the check is in a new
  non-hot `start` function that every run function goes through.
- Tests: `tests/run_entry_state.rs` (P2): 3,000 seeded sequences of runs
  that halt leaving values, fault part way, pause and resume, flagged and
  not, with `reset_vm`; and every ordered pair of runs from a small set.
  Negative controls run: removing the entry check fails with
  `StackOverflow` in a started run; removing the validator's capability test
  fails with `UnsupportedCapability`. Seven dispatch tests and two
  handle-retry tests that ran a second program on a stack the first left now
  use a flagged module, or assert the refusal and recover with `reset_vm`.
