## Unreleased — foreground runs and console chunks, for real boards

Found by driving the BVM20 bench's live firmware on a Raspberry Pi Pico from
Lua. Both options already existed in `board-vm-session` and the AWK client;
the Lua client could not ask for them.

- `board:run(program, { foreground = true })` and
  `board:run_id(id, budget, true)` send `run <id> <budget> foreground`.
  Without it every run is a background run: a real board runs one slice and
  answers `running`, and firmware that does not poll the run (the bench
  firmware) never finishes it. On the Pico a five-pulse blink stopped after
  13 of its 92 instructions.
- `bvm.open{ console_prefix = "#BVM", port = ... }` passes
  `--console-prefix`. Without it the text the bench firmware prints after a
  run reached the next session's frame decoder: on the Pico, five of ten
  back-to-back sessions failed with `transport: Transport(Io)`, alternating
  with successes. With it, ten of ten halted.
- `run` checks `foreground` before the upload writes anything, like its other
  options; a non-boolean is a `usage` error.
- Tests: the run line with and without `foreground`, the `--console-prefix`
  flag, and two new usage errors. 35 tests, 100% line coverage. Negative
  control: a client that drops the `foreground` word fails the new test.
