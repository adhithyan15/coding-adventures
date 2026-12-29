## Unreleased — a chunk or an end over a paused run releases it

- BVM22's release table: a paused background run that is discarded is
  released. `handle_program_chunk` and `handle_program_end` dropped the
  paused run with `self.background = None` when they overwrote the bytes it
  describes, which forgot it without releasing what it held. They now call
  `discard_background()`, which releases it (and runs the fault-stop hook if
  that fails). `PROGRAM_BEGIN` already stops a paused run, so only a state
  reached another way gets here; the write must still not drop a held pin.
- Test: a chunk, and an end, over a paused run that holds a pin close it.
