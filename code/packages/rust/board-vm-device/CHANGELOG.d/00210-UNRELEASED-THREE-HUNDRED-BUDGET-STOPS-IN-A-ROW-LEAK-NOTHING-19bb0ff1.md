## Unreleased — three hundred budget stops in a row leak nothing

- `tests/release_paths.rs` gains
  `many_budget_ended_runs_without_a_reset_never_fill_the_handle_table`, from
  the step 1 re-review: 300 foreground runs that end at their budget, with
  no RESET_VM between them, on a device with four handle slots. Each run
  must end with nothing open on the board or the stack, and all 300 opens
  of pin 2 must succeed, so one leaked handle per run would fail by the
  fifth run. Test only; no behaviour changes.
