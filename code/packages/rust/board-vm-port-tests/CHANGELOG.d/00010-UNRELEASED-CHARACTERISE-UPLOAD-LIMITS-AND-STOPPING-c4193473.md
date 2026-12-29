## Unreleased: characterise upload limits and stopping

- New test-only crate. `upload_size_limits` records that every board port takes at most 248 module bytes (#24181).
- `stop_running_program` records which firmware loops advance and stop a background run, and that `time_budget_ms` is ignored (#24182).
