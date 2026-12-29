## Unreleased: characterise upload limits and stopping

- New test-only crate. `upload_size_limits` records that every board port takes at most 248 module bytes (#24181).
- `stop_running_program` records which firmware loops advance and stop a background run, and that `time_budget_ms` is ignored (#24182).
- After BVM22 step 1: the fake chips implement the required release methods, and `a_budget_exceeded_foreground_run_cannot_be_resumed` now asserts that a run ended by its budget leaves no open handle and releases its pin.
