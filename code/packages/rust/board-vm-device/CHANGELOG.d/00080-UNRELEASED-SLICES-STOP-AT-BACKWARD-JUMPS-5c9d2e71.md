## Unreleased — a background slice stops at a backward jump

- No code change in this crate. `board-vm-runtime` now checks the instruction
  budget only at slice entry and after taken backward jumps (BVM03,
  "Instruction Budget"), so a slice of `DEFAULT_BACKGROUND_INSTRUCTION_SLICE`
  (13) instructions no longer stops at exactly 13:
  - the first slice of the blink program runs its 3 setup instructions and
    one whole 11-instruction lap (14);
  - each later slice runs two laps (22), because one lap is short of 13.
  A slice still executes at most its budget minus one plus the program's
  length in bytes, and a foreground `RUN` reports the exact count.
- Tests updated to those counts. `tests/hostile_input.rs` leaves a pin open
  with a new looping module (`held_pin_module`): a budget no longer stops the
  straight-line blink module after its open.
- Open question for the owner: with a slice of 13, a board running blink in
  the background now answers its host after two laps instead of about one.
  A slice of 11 or less would make it one lap.
