### Changed (review round 3)

- `step()` now masks the program counter on **every** running path (option (a) of the review): a
  taken `RET`/`Rcc` that pops a wide word 1 leaves `pc <= 0x3FFF`. Reachable states are unchanged
  (their words are 14-bit). Other stack words pass through unchanged; halted and undefined steps
  return the state as it was. Pinned by `step_never_panics_on_illegal_states`.
- `tests/model.rs`: halted and halted+fault stutters over all 256 bytes (random states and a
  depth x fault grid); `step_lanes` over 64 distinct lanes (halted and faulting among them)
  against `step`; `from_parts` returns what it was given; `State::check` error precedence;
  `Machine::run` counts a faulting step; every `OpInfo` column against the table; F10 test.
- `tests/directed.rs`: the program now lives at `0x1000` behind a `JMP`, so all six memory values are
  really placed at `M = 0x0000`.

