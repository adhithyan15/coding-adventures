## Unreleased — a RUN at the wrong stack depth is InvalidProgram

- A `RUN` the runtime refuses to start because the operand stack is not at
  the module's entry depth (BVM22, "Run entry state") is answered
  `InvalidProgram`, "invalid program", with no bytecode offset, and changes
  nothing. The reset flag or `RESET_VM` recovers.
- Consequence, recorded in BVM22: a module flagged
  `FLAG_PROGRAM_REQUESTS_PERSISTENT_HANDLES` is always refused on the device,
  since an upload empties the stack.
- Tests: `tests/run_entry_state.rs`, P2 on the wire over 400 random
  sequences of uploads, runs (reset, background), `STOP` and background
  polls, with programs that can fail only on the stack.
