## Unreleased — `elapsed_ms` is the run's duration, not the board's clock

- RUN_REPORT's `elapsed_ms` was the board's millisecond clock when the report
  was made: on a Raspberry Pi Pico, 218,158 ms for a one-second program, and
  growing with wall-clock time between sessions. It is now the time since the
  RUN that started the run, taken with wrapping subtraction so a run that
  spans the 32-bit clock's wrap reports its true length.
- A background run records the clock when its RUN began; every slice's report
  measures from there. STOP reports how long the stopped run had been
  running, or 0 if none was (it reported the clock).
- BVM01 now defines the field; it gave only its type.
- Found by driving the BVM20 bench's live firmware from the Lua session
  client. The fake HAL's clock starts at zero, which made the clock reading
  and the duration agree in every existing test; no test asserted the field.
- Tests: a foreground run started at a clock of 1,000,000 ms reports exactly
  the time it slept; a background run started 10 ms before the u32 wrap
  reports, at every slice and at STOP, the wrapped difference; STOP with
  nothing running reports 0. The fake HAL's clock now wraps as a board's does
  (it panicked on overflow). Negative control: the old behaviour fails both
  tests.
