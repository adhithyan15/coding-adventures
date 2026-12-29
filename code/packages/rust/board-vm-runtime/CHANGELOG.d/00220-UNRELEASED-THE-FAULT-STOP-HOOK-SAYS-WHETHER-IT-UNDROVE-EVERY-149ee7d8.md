## Unreleased — the fault-stop hook says whether it undrove everything

- `BoardHal::fault_stop` now returns `bool`: whether every release it
  attempted succeeded. It still attempts every one after a failure.
- `Abandoned` gains `pins_still_driven`, set when the hook answered
  `false`, and `is_empty()` is false while it is set.
  `fault_stop_and_abandon` still forgets everything, so the board does not
  lock, but no longer lets a caller report a clean reset when a pin may
  still be driven (security round 2, item 1).
- Tests: `a_failing_fault_stop_is_reported_and_still_resets` (unit) and
  P10's `a_fault_stop_that_fails_is_reported_as_pins_still_driven`, which
  checks the model's pin state against the report; the strict control test
  now ends with a clean `fault_stop_and_abandon`.
