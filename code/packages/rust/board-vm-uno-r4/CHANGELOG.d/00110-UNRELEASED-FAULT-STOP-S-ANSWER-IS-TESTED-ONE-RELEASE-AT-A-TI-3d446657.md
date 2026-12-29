## Unreleased — fault_stop's answer is tested one release at a time

- `tests/release.rs` gains `fault_stop_reports_each_single_failed_release`:
  for the Minima and the WiFi, each release and close `fault_stop` makes
  (every GPIO pin, PWM pin, the DAC, every bus, the WiFi's matrix) is made
  to fail on its own, and `fault_stop` must answer `false` while still
  attempting every release. The earlier test failed every release at once,
  so a `fault_stop` that ignored one result (the step 1 re-review's
  surviving mutation, a bus close) still answered `false` there.
- The test `Recorder` gains `fail_only`, a single release to fail.
- Tests only; no behaviour changes.
