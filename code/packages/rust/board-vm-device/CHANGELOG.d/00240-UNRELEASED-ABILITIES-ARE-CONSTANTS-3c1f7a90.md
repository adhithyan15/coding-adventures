### Changed (BVM22a step 3.1c)

- A program is validated once, at `PROGRAM_END`, against the HAL's `FEATURES`. The per-`RUN` admission and the intersection with the descriptor's list are gone. Added `table_lists_exactly` for board crates' tests.
