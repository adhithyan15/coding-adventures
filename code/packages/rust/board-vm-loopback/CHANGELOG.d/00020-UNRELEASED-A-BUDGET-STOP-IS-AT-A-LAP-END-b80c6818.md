## Unreleased — a budget stop is at a lap end

- No code change in this crate. `board-vm-runtime` now checks the instruction
  budget only at slice entry and after taken backward jumps (BVM03,
  "Instruction Budget"), so a `RUN` of the blink fixture with a budget of 3
  no longer stops after the open: it reports `BudgetExceeded` with 14
  instructions executed (3 of setup and one 11-instruction lap), 500 virtual
  milliseconds and one open handle.
- `tests/public_observer.rs`
  (`public_run_and_reset_frames_report_ids_status_and_empty_cleanup`) expects
  those values, and checks the first event (the open), the last (the close
  that `RESET_VM` makes) and the count of six. The edit keeps the file's line
  numbers, which the verification profile cites.
