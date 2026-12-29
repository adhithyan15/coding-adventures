## Unreleased — a background slice is one lap

- **Behaviour change.** `DEFAULT_BACKGROUND_INSTRUCTION_SLICE` is 1; it was
  13. `board-vm-runtime` now checks the instruction budget only at slice
  entry and after taken backward jumps (BVM03, "Instruction Budget"), so a
  budget of 1 means "stop at the first backward jump": one lap of the loop
  the program is in, or the rest of a program that never loops back. The old
  13 would have run two laps of the 11-instruction blink loop per slice,
  about a second of its sleeps, before the device looked at its transport
  again.
- `poll_background` still clamps the budget it is given to that constant, so
  every background slice is one lap whatever a caller asks for. A slice
  executes at most the program's length in bytes.
- For the blink program: the first slice runs its 3 setup instructions and
  one 11-instruction lap (14); each later slice runs one lap (11). A
  foreground `RUN` reports the exact count, as before.
- Cost: a program whose laps are very short does little work between two
  looks at the transport.
- Tests updated to those counts, and one now polls twice with a requested
  budget of 100 to show that a slice is never two laps.
  `tests/hostile_input.rs` leaves a pin open with a new looping module
  (`held_pin_module`): a budget no longer stops the straight-line blink
  module after its open.
