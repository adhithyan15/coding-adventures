## 0.5.3 — guarded fuzzing (#22830)

- Add `fuzz::fuzz_target_guarded`, which turns a panic into a minimized
  `Crash` instead of failing the test.
- Add optional `fuzz::Budgets`: per-input steps (`Timeout`), per-input
  allocated bytes (`Oom`, refused if the counting allocator is absent) and a
  campaign wall-clock limit read from a caller-injected `fuzz::Clock`.
- Add `fuzz::StepCounter`, `fuzz::GuardedReport` (with opaque
  `failure_lines` and `is_clean`, which rejects a time-truncated campaign)
  and `fuzz::GuardError`.
- Add the optional `Budgets::max_crash_records` cap (default: none).
- `CrashRecord`'s `Debug` output now redacts `minimal_input`, so printing a
  report no longer leaks the crashing input.
- `fuzz_target` and `FuzzOptions` are unchanged.
